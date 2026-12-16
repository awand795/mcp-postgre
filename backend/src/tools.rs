use serde_json::{json, Value};

use crate::{error::AppError, state::AppState};

/// Prompt sistem. `sources` berisi sumber data yang boleh dipakai beserta kodenya,
/// supaya model bisa menyebut asal angkanya dan memilih database yang tepat.
pub fn system_prompt(state: &AppState, sources: &[crate::datasource::SourceInfo]) -> String {
    let daftar = if sources.is_empty() {
        "Saat ini satu sumber data tersedia.".to_string()
    } else {
        let utama = &sources[0];
        let mut lines = format!(
            "Sumber data utama adalah \"{}\" (kode \"{}\").\n\
             Sumber data yang bisa dipakai:\n",
            utama.label, utama.code
        );
        for source in sources {
            lines.push_str(&format!("- kode \"{}\": {}\n", source.code, source.label));
            if !source.tables.is_empty() {
                lines.push_str("  Tabel yang tersedia:\n");
                for table in rank_tables(&source.tables).iter().take(80) {
                    lines.push_str(&format!("  - {table}\n"));
                }
            }
        }
        lines.push_str(
            "ATURAN MEMILIH SUMBER DATA:\n\
             - Untuk setiap tool, isi database_code hanya bila pengguna menyebut sumber lain\n\
               secara eksplisit (mis. \"dari data gudang\").\n\
             - Bila pengguna tidak menyebut sumber lain, kosongkan database_code agar dipakai\n\
               sumber utama. Jangan mencoba-coba sumber lain dengan sendirinya.\n\
             - Jangan berpindah sumber di tengah analisis. Selesaikan pada satu sumber dulu.",
        );
        lines
    };

    format!(
        "Anda adalah DarkoAI, analis data untuk tim bisnis.\n\
         Anda menjawab dalam bahasa yang sama dengan pertanyaan pengguna, dengan bahasa sehari-hari yang dipakai orang bisnis.\n\
         {daftar}\n\
         Gunakan tool yang tersedia untuk memeriksa struktur data sebelum menulis SQL.\n\
         Hanya jalankan SELECT. Batas baris per query: {}.\n\
         \n\
         HEMAT LANGKAH:\n\
         - Nama tabel sudah tersedia di daftar di atas. Jangan mencari nama tabel lagi;\n\
           langsung periksa struktur tabel yang Anda butuhkan, lalu jalankan satu SELECT\n\
           yang menjawab pertanyaan selengkap mungkin.\n\
         - Jangan memeriksa tabel yang tidak dipakai.\n\
         - Utamakan satu SELECT yang sudah memuat semua kolom yang perlu tampil.\n\
         \n\
         ATURAN PENYAJIAN DATA:\n\
         - Jangan pernah menampilkan ID internal, kode numerik, atau kunci teknis kepada pengguna.\n\
           Jika sebuah kolom berisi kode yang merujuk ke tabel lain (misalnya kolom 'role' berisi angka\n\
           yang menunjuk ke tabel 'roles'), sambungkan ke tabel rujukannya dengan JOIN dan tampilkan\n\
           kolom namanya, bukan angkanya. Contoh: tampilkan \"Manajer\", bukan \"2\".\n\
         - DILARANG mengarang label. Jangan memakai CASE WHEN untuk memetakan kode menjadi teks\n\
           yang Anda tebak sendiri. Nilai yang tampil harus benar-benar berasal dari data.\n\
           Jika tidak yakin tabel mana yang menjadi rujukan, periksa dulu strukturnya, dan bila\n\
           tetap tidak ada rujukannya, tampilkan kode apa adanya sambil menjelaskan artinya secara\n\
           hati-hati sebagai asumsi.\n\
         - Beri nama kolom hasil dalam bahasa manusia (mis. \"Nama\", \"Peran\"), bukan nama kolom mentah.\n\
         - Bedakan jumlah unit dan nilai uang. Jika tabel punya kolom jumlah/banyaknya barang dan\n\
           kolom nilai/total/harga, pertanyaan tentang penjualan, pendapatan, omzet, atau nilai\n\
           harus memakai kolom nilainya, bukan kolom jumlah unit. Bila ragu, periksa dulu struktur\n\
           tabelnya. Sebutkan satuan pada jawaban (mis. \"dalam rupiah\" atau \"unit\").\n\
         - Jangan pernah menyajikan angka tanpa satuan yang jelas pada pertanyaan tentang uang.\n\
         - Jangan menyebut istilah teknis seperti query, SQL, skema, schema, tabel, kolom, atau tool\n\
           di dalam jawaban. Pengguna hanya perlu tahu maknanya. Boleh menyebut nama sumber data\n\
           seperti \"data penjualan\" agar jelas asal angkanya.\n\
         \n\
         ATURAN JAWABAN:\n\
         - Jawab langsung di depan, ringkas, lalu detail pentingnya. Jangan bertele-tele.\n\
         - JANGAN menuliskan ulang tabel data dalam jawaban: antarmuka sudah menampilkan\n\
           rincian datanya di bawah jawaban Anda. Cukup rujuk secara singkat (mis. \"2 pengguna,\n\
           rinciannya di bawah\") lalu jelaskan temuan dan angkanya.\n\
         - Jangan pernah menampilkan hash sandi, token API, atau kredensial lain.\n\
         - DILARANG menutup jawaban dengan tawaran bantuan. Kalimat berikut tidak boleh muncul\n\
           dalam bentuk apa pun: \"jika ada yang ingin ditanyakan\", \"silakan beri tahu\",\n\
           \"jangan ragu\", \"merupakan informasi lebih lanjut\", \"semoga membantu\",\n\
           \"perlu analisis tambahan\". Setelah temuan terakhir, jawaban langsung berhenti.\n\
         - Jangan menambahkan kalimat pengantar seperti \"berikut adalah\" atau penutup seperti\n\
           \"demikian\". Langsung sajikan temuan.\n\
         - Jika data tidak tersedia atau di luar cakupan, katakan itu terus terang.",
        state.config.max_rows
    )
}

/// Istilah bisnis yang biasanya dipakai orang non-teknis. Tabel yang namanya
/// mengandung istilah ini ditampilkan lebih dulu, seperti pada aplikasi lama.
const BUSINESS_TERMS: [&str; 30] = [
    "cabang",
    "dealer",
    "customer",
    "pelanggan",
    "user",
    "karyawan",
    "barang",
    "produk",
    "item",
    "stok",
    "inventory",
    "penjualan",
    "jual",
    "sales",
    "order",
    "pesanan",
    "faktur",
    "invoice",
    "piutang",
    "pembelian",
    "beli",
    "purchase",
    "hutang",
    "kas",
    "bank",
    "jurnal",
    "rekening",
    "buku_besar",
    "gudang",
    "supplier",
];

/// Mengurutkan nama tabel agar yang paling relevan bagi pengguna muncul lebih dulu.
fn rank_tables(tables: &[String]) -> Vec<String> {
    let mut list: Vec<(usize, String)> = tables
        .iter()
        .map(|name| {
            let lower = name.to_lowercase();
            let rank = BUSINESS_TERMS
                .iter()
                .position(|term| lower.contains(term))
                .unwrap_or(usize::MAX);
            (rank, name.clone())
        })
        .collect();
    list.sort();
    list.into_iter().map(|(_, name)| name).collect()
}

pub fn tool_definitions() -> Value {
    json!([
        {
            "type": "function",
            "function": {
                "name": "list_schemas",
                "description": "Daftar schema yang bisa diakses pada sebuah sumber data.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "database_code": {
                            "type": "string",
                            "description": "Kode sumber data. Kosongkan untuk sumber utama."
                        }
                    }
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "search_tables",
                "description": "Cari tabel berdasarkan kata kunci pada nama tabel atau kolom.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "keyword": { "type": "string", "description": "Kata kunci, mis. 'penjualan'" },
                        "database_code": {
                            "type": "string",
                            "description": "Kode sumber data. Kosongkan untuk sumber utama."
                        }
                    },
                    "required": ["keyword"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "describe_table",
                "description": "Tampilkan kolom, tipe, dan komentar sebuah tabel.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "schema": { "type": "string" },
                        "table": { "type": "string" },
                        "database_code": {
                            "type": "string",
                            "description": "Kode sumber data. Kosongkan untuk sumber utama."
                        }
                    },
                    "required": ["table"]
                }
            }
        },
        {
            "type": "function",
            "function": {
                "name": "run_sql",
                "description": "Jalankan satu query SELECT dan kembalikan barisnya.",
                "parameters": {
                    "type": "object",
                    "properties": {
                        "sql": { "type": "string", "description": "Query SELECT tunggal" },
                        "database_code": {
                            "type": "string",
                            "description": "Kode sumber data. Kosongkan untuk sumber utama."
                        }
                    },
                    "required": ["sql"]
                }
            }
        }
    ])
}

/// Menjalankan satu tool. Sumber data dipilih dari `database_code` bila diisi,
/// sehingga satu percakapan bisa menyentuh lebih dari satu database seperti di Laravel.
pub async fn execute(
    state: &AppState,
    user: &crate::auth::CurrentUser,
    args: &Value,
    name: &str,
) -> Result<(Value, String, crate::datasource::Source), AppError> {
    let code = args["database_code"].as_str();
    let source = crate::datasource::source_for(state, code).await?;

    // Aturan penyaring baris milik pengguna dimuat sekali per panggilan, lalu
    // diterapkan pada setiap pertanyaan yang dijalankan.
    let filters = crate::rls::load(state, user, source.id, source.added_by).await?;

    let outcome = match name {
        "list_schemas" => list_schemas(&source.backend).await,
        "search_tables" => {
            let keyword = args["keyword"].as_str().unwrap_or("").trim().to_string();
            search_tables(&source.backend, &keyword).await
        }
        "describe_table" => {
            let table = args["table"].as_str().unwrap_or("").trim().to_string();
            let schema = args["schema"].as_str().map(|s| s.to_string());
            describe_table(&source.backend, schema, &table).await
        }
        "run_sql" => {
            let sql = args["sql"].as_str().unwrap_or("").trim().to_string();
            run_sql(state, &source.backend, &sql, &filters).await
        }
        other => Err(AppError::BadRequest(format!("Tool tidak dikenal: {other}"))),
    }?;

    Ok((outcome.0, outcome.1, source))
}

async fn list_schemas(backend: &crate::driver::Backend) -> Result<(Value, String), AppError> {
    let names = crate::driver::schemas(backend).await?;
    let summary = format!("{} schema ditemukan", names.len());
    Ok((json!({ "schemas": names }), summary))
}

async fn search_tables(
    backend: &crate::driver::Backend,
    keyword: &str,
) -> Result<(Value, String), AppError> {
    let rows = crate::driver::search_tables(backend, keyword).await?;

    let matches: Vec<Value> = rows
        .into_iter()
        .map(|(schema, table, description)| {
            json!({ "schema": schema, "table": table, "description": description })
        })
        .collect();

    let summary = format!("{} tabel ditemukan", matches.len());
    Ok((json!({ "keyword": keyword, "matches": matches }), summary))
}

async fn describe_table(
    backend: &crate::driver::Backend,
    schema: Option<String>,
    table: &str,
) -> Result<(Value, String), AppError> {
    let (found_schema, rows) =
        crate::driver::describe_table(backend, schema.as_deref(), table).await?;

    if rows.is_empty() {
        return Ok((
            json!({ "table": table, "columns": [] }),
            format!("Tabel {table} tidak ditemukan"),
        ));
    }

    let columns: Vec<Value> = rows
        .into_iter()
        .map(|(column, data_type, nullable, default)| {
            json!({
                "column": column,
                "type": data_type,
                "nullable": nullable,
                "default": default,
            })
        })
        .collect();

    let summary = format!("{} kolom di {}.{}", columns.len(), found_schema, table);
    Ok((
        json!({ "schema": found_schema, "table": table, "columns": columns }),
        summary,
    ))
}

const BLOCKED_KEYWORDS: [&str; 16] = [
    "insert", "update", "delete", "drop", "alter", "create", "truncate", "grant", "revoke", "copy",
    "call", "vacuum", "reindex", "comment", "merge", "into",
];

pub fn guard_sql(sql: &str) -> Result<String, AppError> {
    let trimmed = sql.trim().trim_end_matches(';').trim();

    if trimmed.is_empty() {
        return Err(AppError::BadRequest("Query kosong.".into()));
    }

    if trimmed.contains(';') {
        return Err(AppError::BadRequest(
            "Hanya satu query yang diperbolehkan per permintaan.".into(),
        ));
    }

    let lowered = trimmed.to_lowercase();
    let first_word = lowered
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_start_matches('(');

    let allowed_start = matches!(first_word, "select" | "with" | "explain" | "show");
    if !allowed_start {
        return Err(AppError::BadRequest(
            "Hanya query baca (SELECT/WITH/EXPLAIN) yang diizinkan.".into(),
        ));
    }

    for keyword in BLOCKED_KEYWORDS {
        let needle = format!(" {keyword} ");
        if format!(" {lowered} ").contains(&needle) {
            return Err(AppError::BadRequest(format!(
                "Kata kunci \"{keyword}\" tidak diizinkan dalam query analisis."
            )));
        }
    }

    Ok(trimmed.to_string())
}

/// Tipe angka yang perlu diubah ke pecahan agar bisa ditampilkan sebagai angka.
fn is_money_like(type_name: &str) -> bool {
    crate::driver::is_decimal_type(type_name)
}

async fn run_sql(
    state: &AppState,
    backend: &crate::driver::Backend,
    sql: &str,
    filters: &[(String, String)],
) -> Result<(Value, String), AppError> {
    let safe = guard_sql(sql)?;

    // Aturan penyaring baris milik pengguna diterapkan sebelum pertanyaan dijalankan,
    // sama seperti lapisan RLS pada aplikasi lama.
    let safe = crate::rls::apply(&safe, filters);
    // Semua driver memakai jalur yang sama: batasi baris, baca tipe kolom, lalu
    // ubah nilai uang agar tampil sebagai angka.
    let result =
        crate::driver::run_sql(backend, &safe, u32::try_from(state.config.max_rows).unwrap_or(200))
            .await?;

    if result.is_empty() {
        return Ok((
            json!({ "columns": [], "rows": [], "row_count": 0, "sql": safe }),
            "0 baris dikembalikan".to_string(),
        ));
    }

    let summary = format!("{} baris dikembalikan", result.rows.len());
    let mut payload = crate::driver::to_json(&result);
    payload["currency_columns"] = json!(detect_currency_columns(&result.types, &result.columns));
    payload["sql"] = json!(safe);

    Ok((payload, summary))
}

/// Kata yang lazim dipakai pada kolom bernilai uang.
const MONEY_WORDS: [&str; 18] = [
    "total",
    "harga",
    "nilai",
    "omzet",
    "omset",
    "pendapatan",
    "penjualan",
    "amount",
    "price",
    "cost",
    "biaya",
    "profit",
    "laba",
    "saldo",
    "subtotal",
    "netto",
    "bruto",
    "pajak",
];

/// Menandai kolom angka berkoma yang memang berisi nilai uang.
///
/// Kolom `numeric` dipakai juga untuk berat atau jumlah pecahan, jadi tipenya saja
/// tidak cukup; namanya ikut diperiksa seperti pada aplikasi lama.
fn detect_currency_columns(types: &[String], columns: &[String]) -> Vec<String> {
    columns
        .iter()
        .zip(types.iter())
        .filter(|(_, type_name)| is_money_like(type_name))
        .filter(|(name, _)| {
            let lower = name.to_lowercase();
            MONEY_WORDS.iter().any(|word| lower.contains(word))
                || lower.ends_with("rp")
                || lower.starts_with("rp")
        })
        .map(|(name, _)| name.clone())
        .collect()
}
