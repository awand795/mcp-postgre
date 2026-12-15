use serde_json::{json, Value};

use crate::{error::AppError, state::AppState};

/// Baris kolom: schema, nama kolom, tipe data, boleh null, nilai bawaan.
type ColumnRow = (String, String, String, Option<String>, Option<String>);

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
    args: &Value,
    name: &str,
) -> Result<(Value, String, crate::datasource::Source), AppError> {
    let code = args["database_code"].as_str();
    let source = crate::datasource::source_for(state, code).await?;

    let outcome = match name {
        "list_schemas" => list_schemas(&source.pool).await,
        "search_tables" => {
            let keyword = args["keyword"].as_str().unwrap_or("").trim().to_string();
            search_tables(&source.pool, &keyword).await
        }
        "describe_table" => {
            let table = args["table"].as_str().unwrap_or("").trim().to_string();
            let schema = args["schema"].as_str().map(|s| s.to_string());
            describe_table(&source.pool, schema, &table).await
        }
        "run_sql" => {
            let sql = args["sql"].as_str().unwrap_or("").trim().to_string();
            run_sql(state, &source.pool, &sql).await
        }
        other => Err(AppError::BadRequest(format!("Tool tidak dikenal: {other}"))),
    }?;

    Ok((outcome.0, outcome.1, source))
}

async fn list_schemas(pool: &sqlx::PgPool) -> Result<(Value, String), AppError> {
    let rows: Vec<(String,)> = sqlx::query_as(
        "SELECT schema_name FROM information_schema.schemata
         WHERE schema_name NOT IN ('pg_catalog','information_schema','pg_toast')
         ORDER BY schema_name",
    )
    .fetch_all(pool)
    .await?;

    let names: Vec<String> = rows.into_iter().map(|(s,)| s).collect();
    let summary = format!("{} schema ditemukan", names.len());
    Ok((json!({ "schemas": names }), summary))
}

async fn search_tables(pool: &sqlx::PgPool, keyword: &str) -> Result<(Value, String), AppError> {
    if keyword.is_empty() {
        return Err(AppError::BadRequest("Kata kunci wajib diisi.".into()));
    }

    let pattern = format!("%{}%", keyword.to_lowercase());
    let rows: Vec<(String, String, Option<String>)> = sqlx::query_as(
        "SELECT c.table_schema, c.table_name, obj_description((quote_ident(c.table_schema)||'.'||quote_ident(c.table_name))::regclass, 'pg_class')
         FROM information_schema.columns c
         WHERE c.table_schema NOT IN ('pg_catalog','information_schema')
           AND (lower(c.table_name) LIKE $1 OR lower(c.column_name) LIKE $1)
         GROUP BY c.table_schema, c.table_name
         ORDER BY c.table_schema, c.table_name
         LIMIT 40",
    )
    .bind(&pattern)
    .fetch_all(pool)
    .await?;

    let matches: Vec<Value> = rows
        .into_iter()
        .map(|(schema, table, description)| {
            json!({ "schema": schema, "table": table, "description": description })
        })
        .collect();

    let summary = format!("{} tabel cocok dengan \"{keyword}\"", matches.len());
    Ok((json!({ "keyword": keyword, "matches": matches }), summary))
}

async fn describe_table(
    pool: &sqlx::PgPool,
    schema: Option<String>,
    table: &str,
) -> Result<(Value, String), AppError> {
    if table.is_empty() {
        return Err(AppError::BadRequest("Nama tabel wajib diisi.".into()));
    }

    let rows: Vec<ColumnRow> = sqlx::query_as(
        "SELECT table_schema, column_name, data_type, is_nullable, column_default
         FROM information_schema.columns
         WHERE table_name = $1 AND ($2::text IS NULL OR table_schema = $2)
         ORDER BY table_schema, ordinal_position",
    )
    .bind(table)
    .bind(schema.clone())
    .fetch_all(pool)
    .await?;

    if rows.is_empty() {
        return Ok((
            json!({ "table": table, "columns": [] }),
            format!("Tabel {table} tidak ditemukan"),
        ));
    }

    let found_schema = rows[0].0.clone();
    let columns: Vec<Value> = rows
        .into_iter()
        .map(|(_, column, data_type, is_nullable, default)| {
            json!({
                "column": column,
                "type": data_type,
                "nullable": is_nullable.as_deref() == Some("YES"),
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

/// Tipe yang bisa dibaca langsung tanpa perlakuan khusus.
fn supported_directly(type_name: &str) -> bool {
    matches!(
        type_name,
        "INT2"
            | "INT4"
            | "INT8"
            | "FLOAT4"
            | "FLOAT8"
            | "BOOL"
            | "TEXT"
            | "VARCHAR"
            | "BPCHAR"
            | "NAME"
            | "DATE"
            | "TIMESTAMP"
            | "TIMESTAMPTZ"
    )
}

/// Tipe angka yang perlu diubah ke pecahan agar bisa ditampilkan sebagai angka.
fn is_money_like(type_name: &str) -> bool {
    matches!(type_name, "NUMERIC" | "MONEY")
}

/// Mengutip nama kolom agar aman dipakai di SQL.
fn quote_ident(name: &str) -> String {
    format!("\"{}\"", name.replace('"', "\"\""))
}

async fn run_sql(
    state: &AppState,
    pool: &sqlx::PgPool,
    sql: &str,
) -> Result<(Value, String), AppError> {
    use sqlx::{Column, Executor, TypeInfo};

    let safe = guard_sql(sql)?;
    let wrapped = format!(
        "SELECT * FROM ({safe}) AS ai_result LIMIT {}",
        state.config.max_rows
    );

    // Satu koneksi dipakai untuk membaca tipe kolom lalu mengambil barisnya agar
    // tipe yang terlihat benar-benar sama dengan yang dikembalikan.
    let mut conn = pool
        .acquire()
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    // Tipe kolom dibaca lebih dulu. Tanpa ini, kolom NUMERIC (uang) gagal didekode
    // dan tampil kosong, padahal angkanya ada.
    let described = conn
        .describe(wrapped.as_str())
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let plan: Vec<(String, String)> = described
        .columns()
        .iter()
        .map(|c| (c.name().to_string(), c.type_info().name().to_string()))
        .collect();

    if plan.is_empty() {
        return Ok((
            json!({ "columns": [], "rows": [], "row_count": 0, "sql": safe }),
            "0 baris dikembalikan".to_string(),
        ));
    }

    let projections: Vec<String> = plan
        .iter()
        .map(|(name, type_name)| {
            let ident = quote_ident(name);
            if is_money_like(type_name) {
                format!("CAST({ident} AS float8) AS {ident}")
            } else if supported_directly(type_name) {
                ident
            } else {
                // Tipe lain (tanggal khusus, enumerasi, larik, bytea) ditampilkan
                // sebagai teks supaya isinya tidak hilang.
                format!("CAST({ident} AS text) AS {ident}")
            }
        })
        .collect();

    let projected = format!(
        "SELECT {} FROM ({safe}) AS ai_result LIMIT {}",
        projections.join(", "),
        state.config.max_rows
    );

    let rows: Vec<sqlx::postgres::PgRow> = sqlx::query(&projected)
        .fetch_all(&mut *conn)
        .await
        .map_err(|e| AppError::BadRequest(format!("Query gagal: {e}")))?;

    let columns: Vec<String> = plan.iter().map(|(name, _)| name.clone()).collect();

    let mut data: Vec<Vec<Value>> = Vec::with_capacity(rows.len());
    for row in &rows {
        use sqlx::{Row, ValueRef};
        let mut cells = Vec::with_capacity(columns.len());
        for index in 0..row.columns().len() {
            let raw = match row.try_get_raw(index) {
                Ok(raw) => raw,
                Err(_) => {
                    cells.push(Value::Null);
                    continue;
                }
            };

            if raw.is_null() {
                cells.push(Value::Null);
                continue;
            }

            let type_name = raw.type_info().name().to_string();
            let cell = match type_name.as_str() {
                "INT2" => row.try_get::<i16, _>(index).map(|v| json!(v)),
                "INT4" => row.try_get::<i32, _>(index).map(|v| json!(v)),
                "INT8" => row.try_get::<i64, _>(index).map(|v| json!(v)),
                "FLOAT4" => row.try_get::<f32, _>(index).map(|v| json!(v)),
                "FLOAT8" => row.try_get::<f64, _>(index).map(|v| json!(v)),
                "BOOL" => row.try_get::<bool, _>(index).map(|v| json!(v)),
                "DATE" | "TIMESTAMP" | "TIMESTAMPTZ" => row
                    .try_get::<chrono::NaiveDateTime, _>(index)
                    .map(|v| json!(v.to_string()))
                    .or_else(|_| {
                        row.try_get::<chrono::NaiveDate, _>(index)
                            .map(|v| json!(v.to_string()))
                    })
                    .or_else(|_| {
                        row.try_get::<chrono::DateTime<chrono::Utc>, _>(index)
                            .map(|v| json!(v.to_rfc3339()))
                    })
                    .or_else(|_| row.try_get::<String, _>(index).map(|v| json!(v))),
                _ => row.try_get::<String, _>(index).map(|v| json!(v)),
            };

            cells.push(cell.unwrap_or(Value::Null));
        }
        data.push(cells);
    }

    let summary = format!("{} baris dikembalikan", data.len());
    Ok((
        json!({
            "columns": columns,
            "rows": data,
            "row_count": data.len(),
            "currency_columns": detect_currency_columns(&plan),
            "sql": safe,
        }),
        summary,
    ))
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
fn detect_currency_columns(plan: &[(String, String)]) -> Vec<String> {
    plan.iter()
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
