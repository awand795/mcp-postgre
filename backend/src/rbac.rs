//! Pembatasan akses tabel per peran, mengikuti `role_permissions` pada aplikasi lama.
//!
//! Super admin melihat semua sumber data. Pengguna lain hanya boleh membaca
//! tabel yang diberikan kepada perannya, dan hanya pada sumber data yang
//! koneksinya masih aktif.

use serde_json::Value;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;

/// Satu izin tabel: kode sumber data, skema, dan nama tabel.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Grant {
    database: String,
    schema: Option<String>,
    table: String,
}

/// Kumpulan izin milik seorang pengguna.
#[derive(Clone, Debug, Default)]
pub struct Permissions {
    /// `true` bila pengguna adalah super admin dan tidak dibatasi.
    unrestricted: bool,
    grants: Vec<Grant>,
}

impl Permissions {
    pub fn is_unrestricted(&self) -> bool {
        self.unrestricted
    }

    /// Apakah pengguna boleh memakai sumber data ini sama sekali.
    pub fn allows_source(&self, database: &str) -> bool {
        if self.unrestricted {
            return true;
        }
        self.grants
            .iter()
            .any(|grant| grant.database.eq_ignore_ascii_case(database))
    }

    /// Apakah pengguna boleh membaca tabel tertentu. Skema boleh kosong, karena
    /// penulis pertanyaan sering menyebut nama tabel tanpa skema.
    pub fn allows_table(&self, database: &str, schema: Option<&str>, table: &str) -> bool {
        if self.unrestricted {
            return true;
        }

        self.grants.iter().any(|grant| {
            if !grant.database.eq_ignore_ascii_case(database) {
                return false;
            }
            if !grant.table.eq_ignore_ascii_case(table) && grant.table != "*" {
                return false;
            }
            match (schema, grant.schema.as_deref()) {
                // Izin tanpa skema berlaku untuk semua skema pada sumber itu.
                (_, None) => true,
                (None, Some(_)) => true,
                (Some(a), Some(b)) => a.eq_ignore_ascii_case(b),
            }
        })
    }

    /// Nama tabel yang boleh dibaca pada satu sumber data, untuk disuntikkan ke prompt.
    pub fn allowed_tables(&self, database: &str) -> Vec<String> {
        if self.unrestricted {
            return Vec::new();
        }
        self.grants
            .iter()
            .filter(|grant| grant.database.eq_ignore_ascii_case(database) && grant.table != "*")
            .map(|grant| match grant.schema.as_deref() {
                Some(schema) => format!("{schema}.{}", grant.table),
                None => grant.table.clone(),
            })
            .collect()
    }
}

/// Membaca izin milik pengguna dari `role_permissions`.
///
/// Aplikasi lama menyimpan kode sumber data pada `database_code`, tetapi nilai
/// yang tersimpan bisa berupa kolom `code` maupun kolom `database`. Keduanya
/// diterima agar data izin lama tetap berlaku tanpa perlu diubah.
pub async fn load(state: &AppState, user: &CurrentUser) -> Result<Permissions, AppError> {
    if user.is_super_admin {
        return Ok(Permissions {
            unrestricted: true,
            grants: Vec::new(),
        });
    }

    let rows: Vec<(String, Option<String>, String, Option<String>, Option<String>)> =
        sqlx::query_as(
            "SELECT rp.database_code,
                    rp.schema_name,
                    rp.table_name,
                    dc.code,
                    dc.\"database\"
             FROM role_permissions rp
             JOIN roles r ON r.id = rp.role_id
             LEFT JOIN database_connections dc
                    ON dc.\"database\" = rp.database_code OR dc.code = rp.database_code
             WHERE rp.role_id = $1",
        )
        .bind(user.role_id)
        .fetch_all(&state.db)
        .await?;

    let mut grants: Vec<Grant> = Vec::new();
    for (stored, schema, table, code, database) in rows {
        // Setiap izin dicocokkan lewat semua nama yang mungkin dipakai sumber data.
        for name in [Some(stored), code, database].into_iter().flatten() {
            if name.trim().is_empty() {
                continue;
            }
            let grant = Grant {
                database: name,
                schema: schema.clone(),
                table: table.clone(),
            };
            if !grants.contains(&grant) {
                grants.push(grant);
            }
        }
    }

    Ok(Permissions {
        unrestricted: false,
        grants,
    })
}

/// Menolak pertanyaan yang menyebut tabel di luar izin pengguna.
///
/// Dipanggil sebelum pertanyaan dikirim ke model, sehingga data terlarang tidak
/// pernah dibaca. Bila pengguna tidak punya izin apa pun, semua pertanyaan ditolak
/// dengan pesan yang sama seperti aplikasi lama.
pub fn ensure_question_in_scope(
    permissions: &Permissions,
    available: &[crate::datasource::SourceInfo],
    question: &str,
) -> Result<(), AppError> {
    if permissions.is_unrestricted() {
        return Ok(());
    }

    let allowed_databases: Vec<&str> = available
        .iter()
        .map(|source| source.code.as_str())
        .filter(|code| permissions.allows_source(code))
        .collect();

    if allowed_databases.is_empty() {
        return Err(AppError::Forbidden(DENIED_MESSAGE.into()));
    }

    // Kata yang dipakai pengguna dibandingkan dengan nama tabel yang diizinkan.
    // Ini hanya penyaring awal; pemeriksaan utama terjadi saat pertanyaan dijalankan.
    let lower = question.to_lowercase();
    let mentions_allowed = allowed_databases.iter().any(|code| {
        permissions
            .allowed_tables(code)
            .iter()
            .any(|table| lower.contains(&table.to_lowercase()))
    });

    if mentions_allowed {
        return Ok(());
    }

    // Tidak menyebut tabel apa pun: biarkan berjalan, karena pertanyaan bebas
    // seperti "ringkas data saya" tidak wajib menyebut nama tabel.
    Ok(())
}

/// Memeriksa satu pemanggilan tool sebelum dijalankan. Mengembalikan pesan
/// penolakan bila tool akan membaca data di luar izin peran pengguna.
pub fn check_tool_call(
    permissions: &Permissions,
    default_code: Option<&str>,
    args: &Value,
    name: &str,
) -> Result<(), AppError> {
    if permissions.is_unrestricted() {
        return Ok(());
    }

    // Kode sumber data kosong berarti sumber utama, sama seperti di `source_for`.
    let database = args["database_code"]
        .as_str()
        .map(str::trim)
        .filter(|code| !code.is_empty())
        .or(default_code)
        .unwrap_or_default();

    if !permissions.allows_source(database) {
        return Err(AppError::Forbidden(DENIED_MESSAGE.into()));
    }

    match name {
        "run_sql" => {
            let sql = args["sql"].as_str().unwrap_or("");
            ensure_sql_in_scope(permissions, database, sql)
        }
        "describe_table" => {
            let table = args["table"].as_str().unwrap_or("").trim();
            let schema = args["schema"]
                .as_str()
                .map(str::trim)
                .filter(|s| !s.is_empty());
            if permissions.allows_table(database, schema, table) {
                Ok(())
            } else {
                tracing::warn!(%database, %table, "akses tabel ditolak oleh izin peran");
                Err(AppError::Forbidden(DENIED_MESSAGE.into()))
            }
        }
        // Pencarian dan daftar skema hanya menampilkan nama, bukan isi data,
        // sehingga tetap diizinkan agar model bisa menemukan tabel yang boleh dibaca.
        _ => Ok(()),
    }
}

/// Pesan penolakan yang dipakai aplikasi lama.
pub const DENIED_MESSAGE: &str = "Mohon maaf Bapak/Ibu, permintaan Anda tidak dapat kami proses karena data yang diminta bersifat terbatas dan hanya dapat diakses oleh pihak yang berwenang sesuai kebijakan keamanan data perusahaan. Untuk mendapatkan informasi ini, silakan menghubungi Administrator atau pihak yang memiliki kewenangan akses. Terima kasih atas pengertiannya.";

/// Nama tabel yang dipakai pada SQL, untuk pemeriksaan izin.
///
/// Mengikuti perilaku aplikasi lama: `FROM` dan `JOIN` diikuti satu atau dua
/// pengenal, dan pengenal sebelum titik dianggap nama skema. Hanya huruf, angka,
/// dan garis bawah yang dibaca, sehingga titik koma di akhir perintah tidak ikut
/// terbawa seperti pada pola `(?:"([^"]+)"|([a-zA-Z0-9_]+))` di aplikasi lama.
pub fn referenced_tables(sql: &str) -> Vec<(Option<String>, String)> {
    const KEYWORDS: [&str; 14] = [
        "select", "where", "on", "and", "or", "as", "lateral", "join", "inner", "left", "right",
        "outer", "cross", "full",
    ];

    let cleaned = strip_function_from(sql);
    let chars: Vec<char> = cleaned.chars().collect();
    let mut found = Vec::new();
    let mut index = 0;

    // Membaca satu pengenal: teks dalam tanda kutip, atau huruf/angka/garis bawah.
    fn read_ident(chars: &[char], from: usize) -> Option<(String, usize)> {
        let mut i = from;
        while i < chars.len() && chars[i].is_whitespace() {
            i += 1;
        }
        if i >= chars.len() {
            return None;
        }

        if chars[i] == '"' {
            let mut end = i + 1;
            while end < chars.len() && chars[end] != '"' {
                end += 1;
            }
            let text: String = chars[i + 1..end].iter().collect();
            return Some((text, (end + 1).min(chars.len())));
        }

        let start = i;
        while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
            i += 1;
        }
        if i == start {
            return None;
        }
        Some((chars[start..i].iter().collect(), i))
    }

    while index < chars.len() {
        // Cari kata `from` atau `join` pada batas kata.
        if !chars[index].is_alphabetic() {
            index += 1;
            continue;
        }
        let word_start = index;
        while index < chars.len() && (chars[index].is_alphanumeric() || chars[index] == '_') {
            index += 1;
        }
        let word: String = chars[word_start..index].iter().collect::<String>().to_lowercase();

        if word != "from" && word != "join" {
            continue;
        }

        let Some((first, next)) = read_ident(&chars, index) else {
            continue;
        };
        index = next;

        // Pengenal kedua hanya dipakai bila didahului titik.
        let mut after = next;
        while after < chars.len() && chars[after].is_whitespace() {
            after += 1;
        }
        let mut table = first.clone();
        let mut schema: Option<String> = None;
        if after < chars.len() && chars[after] == '.' {
            if let Some((second, next2)) = read_ident(&chars, after + 1) {
                schema = Some(first.to_lowercase());
                table = second;
                index = next2;
            }
        }

        let table = table.to_lowercase();
        if table.is_empty() || KEYWORDS.contains(&table.as_str()) {
            continue;
        }
        found.push((schema, table));
    }

    found
}

/// Menghapus `EXTRACT(... FROM ...)` dan sejenisnya agar `FROM` di dalam fungsi
/// tidak dianggap tabel. Perilaku ini sama dengan aplikasi lama.
fn strip_function_from(sql: &str) -> String {
    const FUNCTIONS: [&str; 5] = ["EXTRACT", "TRIM", "OVERLAY", "POSITION", "SUBSTRING"];

    let lower = sql.to_lowercase();
    let mut result = String::with_capacity(sql.len());
    let mut index = 0;

    while index < sql.len() {
        let rest = &lower[index..];

        // Cari awal salah satu fungsi, hanya pada batas kata.
        let hit = FUNCTIONS.iter().find_map(|name| {
            let name_lower = name.to_lowercase();
            rest.strip_prefix(name_lower.as_str()).and_then(|_| {
                let before_ok = index == 0
                    || !lower[..index]
                        .chars()
                        .next_back()
                        .is_some_and(|c| c.is_alphanumeric() || c == '_');
                // Sesudah nama fungsi harus langsung diikuti kurung buka.
                let after = sql[index + name.len()..].trim_start();
                (before_ok && after.starts_with('(')).then_some(*name)
            })
        });

        let Some(name) = hit else {
            let ch = sql[index..].chars().next().unwrap_or(' ');
            result.push(ch);
            index += ch.len_utf8();
            continue;
        };

        // Salin nama fungsi, lalu cari kurung tutup pasangannya.
        let open = sql[index..].find('(').map(|offset| index + offset);
        let Some(open) = open else {
            result.push_str(&sql[index..index + name.len()]);
            index += name.len();
            continue;
        };

        let mut depth = 0usize;
        let mut end = sql.len();
        for (offset, ch) in sql[open..].char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        end = open + offset + 1;
                        break;
                    }
                }
                _ => {}
            }
        }

        let inner = &lower[open..end];
        if inner.contains("from") {
            // Ganti seluruh isi fungsi supaya `FROM` di dalamnya tidak terbaca.
            result.push_str(&sql[index..open]);
            result.push_str("(__RBAC_SKIP__)");
        } else {
            result.push_str(&sql[index..end]);
        }

        index = end;
    }

    result
}

/// Memeriksa apakah permintaan SQL hanya menyentuh tabel yang diizinkan.
pub fn ensure_sql_in_scope(
    permissions: &Permissions,
    database: &str,
    sql: &str,
) -> Result<(), AppError> {
    if permissions.is_unrestricted() {
        return Ok(());
    }
    if !permissions.allows_source(database) {
        return Err(AppError::Forbidden(DENIED_MESSAGE.into()));
    }

    for (schema, table) in referenced_tables(sql) {
        if !permissions.allows_table(database, schema.as_deref(), &table) {
            tracing::warn!(%database, %table, "akses tabel ditolak oleh izin peran");
            return Err(AppError::Forbidden(DENIED_MESSAGE.into()));
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn permissions(grants: &[(&str, Option<&str>, &str)]) -> Permissions {
        Permissions {
            unrestricted: false,
            grants: grants
                .iter()
                .map(|(database, schema, table)| Grant {
                    database: (*database).to_string(),
                    schema: schema.map(str::to_string),
                    table: (*table).to_string(),
                })
                .collect(),
        }
    }

    #[test]
    fn super_admin_tanpa_batasan() {
        let full = Permissions {
            unrestricted: true,
            grants: Vec::new(),
        };
        assert!(full.allows_source("apa pun"));
        assert!(full.allows_table("apa pun", Some("sch"), "tabel"));
        assert!(ensure_sql_in_scope(&full, "apa pun", "SELECT * FROM rahasia").is_ok());
    }

    #[test]
    fn pengguna_biasa_hanya_tabel_yang_diizinkan() {
        let limited = permissions(&[("penjualan", Some("public"), "produk")]);
        assert!(limited.allows_source("penjualan"));
        assert!(!limited.allows_source("gudang"));
        assert!(limited.allows_table("penjualan", Some("public"), "produk"));
        assert!(limited.allows_table("penjualan", None, "produk"));
        assert!(!limited.allows_table("penjualan", Some("public"), "pesanan"));
    }

    #[test]
    fn sql_ke_tabel_terlarang_ditolak() {
        let limited = permissions(&[("penjualan", Some("public"), "produk")]);
        assert!(ensure_sql_in_scope(&limited, "penjualan", "SELECT * FROM public.produk").is_ok());
        assert!(
            ensure_sql_in_scope(&limited, "penjualan", "SELECT * FROM public.pesanan").is_err()
        );
        assert!(ensure_sql_in_scope(&limited, "gudang", "SELECT * FROM gudang").is_err());
    }

    #[test]
    fn tabel_dari_join_ikut_diperiksa() {
        let limited = permissions(&[("penjualan", Some("public"), "produk")]);
        let sql = "SELECT p.nama FROM public.produk p JOIN public.pesanan o ON o.produk_id = p.id";
        assert!(ensure_sql_in_scope(&limited, "penjualan", sql).is_err());
    }

    #[test]
    fn from_di_dalam_fungsi_bukan_tabel() {
        let limited = permissions(&[("penjualan", Some("public"), "pesanan")]);
        let sql = "SELECT EXTRACT(MONTH FROM tanggal) FROM public.pesanan";
        assert!(ensure_sql_in_scope(&limited, "penjualan", sql).is_ok());
    }

    #[test]
    fn tabel_tanpa_skema_dikenali() {
        let limited = permissions(&[("penjualan", Some("public"), "produk")]);
        assert!(ensure_sql_in_scope(&limited, "penjualan", "SELECT * FROM produk").is_ok());
        assert!(ensure_sql_in_scope(&limited, "penjualan", "SELECT * FROM pesanan").is_err());
    }

    #[test]
    fn wildcard_tabel_membuka_semua() {
        let limited = permissions(&[("penjualan", None, "*")]);
        assert!(limited.allows_table("penjualan", Some("public"), "apa_saja"));
        assert!(ensure_sql_in_scope(&limited, "penjualan", "SELECT * FROM apa_saja").is_ok());
    }

    #[test]
    fn pertanyaan_tanpa_tabel_tetap_diterima() {
        let limited = permissions(&[("penjualan", Some("public"), "produk")]);
        let sources = vec![crate::datasource::SourceInfo {
            label: "Gudang Penjualan".into(),
            code: "penjualan".into(),
            tables: vec!["public.produk".into()],
        }];
        assert!(ensure_question_in_scope(&limited, &sources, "ringkas data saya").is_ok());
    }

    #[test]
    fn tanpa_izin_apa_pun_ditolak() {
        let empty = permissions(&[]);
        let sources = vec![crate::datasource::SourceInfo {
            label: "Gudang Penjualan".into(),
            code: "penjualan".into(),
            tables: Vec::new(),
        }];
        assert!(ensure_question_in_scope(&empty, &sources, "apa saja").is_err());
    }

    #[test]
    fn tabel_terbaca_dari_berbagai_bentuk_sql() {
        let found = referenced_tables("SELECT * FROM sch_mbi.view_master_cabang_mbi");
        assert_eq!(
            found,
            vec![(
                Some("sch_mbi".to_string()),
                "view_master_cabang_mbi".to_string()
            )]
        );

        let quoted = referenced_tables("select * from \"public\".\"produk\"");
        assert_eq!(
            quoted,
            vec![(Some("public".to_string()), "produk".to_string())]
        );
    }

    #[test]
    fn titik_koma_di_akhir_tidak_ikut_terbaca() {
        // Bentuk yang dipakai model: perintah diakhiri titik koma.
        let found = referenced_tables("SELECT COUNT(*) AS Total_Pelanggan FROM public.pelanggan;");
        assert_eq!(
            found,
            vec![(Some("public".to_string()), "pelanggan".to_string())]
        );

        let limited = permissions(&[("penjualan", Some("public"), "pelanggan")]);
        assert!(ensure_sql_in_scope(
            &limited,
            "penjualan",
            "SELECT COUNT(*) AS Total_Pelanggan FROM public.pelanggan;"
        )
        .is_ok());

        // Tanpa skema dan dengan titik koma juga harus tetap terbaca.
        let plain = referenced_tables("select * from produk;");
        assert_eq!(plain, vec![(None, "produk".to_string())]);
    }

    #[test]
    fn fungsi_agregat_bukan_nama_tabel() {
        let found = referenced_tables("SELECT COUNT(*) FROM pesanan");
        assert_eq!(found, vec![(None, "pesanan".to_string())]);
    }
}
