//! Pembatasan baris data per pengguna (RLS), mengikuti aplikasi lama.
//!
//! Admin dapat menetapkan aturan penyaring untuk sebuah tabel pada profil pengguna.
//! Saat pengguna itu bertanya, setiap tabel yang muncul pada `FROM`/`JOIN` diganti
//! dengan subquery yang sudah disaring, sehingga aturan tetap berlaku walaupun model
//! menyusun pertanyaannya sendiri.
//!
//! Perilaku mengikuti `QueryService` (lapisan 5.8): super admin tidak dibatasi, dan
//! admin yang menambahkan sumber data itu sendiri juga tidak dibatasi pada sumber
//! tersebut.

use serde::Serialize;
use serde_json::Value;

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;

/// Kata yang tidak boleh dianggap sebagai alias tabel.
const CLAUSE_KEYWORDS: [&str; 15] = [
    "where", "on", "join", "inner", "left", "right", "full", "cross", "natural", "group", "order",
    "having", "limit", "union", "window",
];

/// Kata berbahaya yang tidak boleh muncul pada nilai aturan.
const DANGEROUS: [&str; 11] = [
    "drop", "delete", "update", "insert", "alter", "truncate", "create", "grant", "revoke", "exec",
    "execute",
];

/// Operator yang diterima pada aturan penyaring.
const OPERATORS: [&str; 11] = [
    "=", "!=", "<>", ">", "<", ">=", "<=", "LIKE", "ILIKE", "IN", "NOT IN",
];

/// Satu aturan penyaring yang sudah dibersihkan.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Rule {
    pub column: String,
    pub operator: String,
    pub value: String,
    pub logic: String,
}

impl Rule {
    /// Membaca satu aturan dari isian admin, lalu membersihkannya.
    ///
    /// Mengikuti `updateTableFilters`: kolom hanya huruf/angka/garis bawah, operator
    /// dibatasi daftar putih, dan nilai yang memuat kata berbahaya dibuang.
    pub fn parse(raw: &Value) -> Option<Rule> {
        let column = raw["column"].as_str().unwrap_or("").trim();
        let value = raw["value"].as_str().map(str::to_string).unwrap_or_else(|| {
            // Nilai boleh dikirim sebagai angka atau teks oleh antarmuka.
            match &raw["value"] {
                Value::Number(number) => number.to_string(),
                Value::Bool(flag) => flag.to_string(),
                _ => String::new(),
            }
        });
        let value = value.trim().to_string();

        let cleaned_column: String = column
            .chars()
            .filter(|c| c.is_ascii_alphanumeric() || *c == '_')
            .collect();

        if cleaned_column.is_empty() || value.is_empty() || is_php_empty(&value) {
            return None;
        }

        // Nilai yang mencoba menulis data ikut dibuang, sama seperti aplikasi lama.
        let lowered = value.to_lowercase();
        let words: Vec<&str> = lowered
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .filter(|w| !w.is_empty())
            .collect();
        if words.iter().any(|word| DANGEROUS.contains(word)) {
            return None;
        }

        let mut operator = raw["operator"].as_str().unwrap_or("=").trim().to_uppercase();
        if !OPERATORS.contains(&operator.as_str()) {
            operator = "=".to_string();
        }

        let mut logic = raw["logic"].as_str().unwrap_or("AND").trim().to_uppercase();
        if logic != "AND" && logic != "OR" {
            logic = "AND".to_string();
        }

        Some(Rule {
            column: cleaned_column,
            operator,
            value,
            logic,
        })
    }
}

/// PHP menganggap "0" sebagai kosong; perilaku itu dibawa agar aturan yang sama
/// tidak berubah arti saat dipindahkan ke sini.
fn is_php_empty(value: &str) -> bool {
    value.is_empty() || value == "0"
}

/// Menyusun klausa `WHERE` dari kumpulan aturan.
pub fn build_where(rules: &[Rule]) -> String {
    let parts: Vec<String> = rules
        .iter()
        .filter(|rule| !rule.column.is_empty() && !rule.value.is_empty())
        .map(|rule| {
            if rule.operator == "IN" || rule.operator == "NOT IN" {
                let values: Vec<String> = rule
                    .value
                    .split(',')
                    .map(|item| {
                        let trimmed = item.trim_matches(|c: char| {
                            c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '"'
                        });
                        format!("'{}'", trimmed.replace('\'', "''"))
                    })
                    .collect();
                format!("{} {} ({})", rule.column, rule.operator, values.join(", "))
            } else {
                format!(
                    "{} {} '{}'",
                    rule.column,
                    rule.operator,
                    rule.value.replace('\'', "''")
                )
            }
        })
        .collect();

    if parts.is_empty() {
        return String::new();
    }

    let mut result = parts[0].clone();
    for (index, part) in parts.iter().enumerate().skip(1) {
        // Logika milik aturan ke-index menentukan cara ia digabung.
        let logic = rules
            .get(index)
            .map(|rule| rule.logic.as_str())
            .unwrap_or("AND");
        result.push(' ');
        result.push_str(logic);
        result.push(' ');
        result.push_str(part);
    }

    result
}

/// Satu pengenal pada SQL: kata biasa atau nama berkutip.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Token {
    Word(String),
    Quoted(String),
    Symbol(char),
    Space,
}

impl Token {
    fn ident_name(&self) -> Option<&str> {
        match self {
            Token::Word(word) => Some(word),
            Token::Quoted(name) => Some(name),
            _ => None,
        }
    }
}

fn tokenize(sql: &str) -> Vec<(Token, usize, usize)> {
    let mut tokens = Vec::new();
    let mut chars = sql.char_indices().peekable();

    while let Some((index, ch)) = chars.next() {
        let start = index;
        if ch.is_whitespace() {
            let mut end = index + ch.len_utf8();
            while let Some((next, peek)) = chars.peek() {
                if !peek.is_whitespace() {
                    break;
                }
                end = next + peek.len_utf8();
                chars.next();
            }
            tokens.push((Token::Space, start, end));
            continue;
        }

        if ch == '"' || ch == '`' || ch == '[' {
            let closing = match ch {
                '[' => ']',
                other => other,
            };
            let mut end = index + ch.len_utf8();
            let mut name = String::new();
            for (next, peek) in chars.by_ref() {
                if peek == closing {
                    end = next + peek.len_utf8();
                    break;
                }
                name.push(peek);
                end = next + peek.len_utf8();
            }
            tokens.push((Token::Quoted(name), start, end));
            continue;
        }

        if ch.is_alphanumeric() || ch == '_' {
            let mut end = index + ch.len_utf8();
            while let Some((next, peek)) = chars.peek() {
                if !(peek.is_alphanumeric() || *peek == '_') {
                    break;
                }
                end = next + peek.len_utf8();
                chars.next();
            }
            tokens.push((Token::Word(sql[start..end].to_string()), start, end));
            continue;
        }

        tokens.push((Token::Symbol(ch), start, index + ch.len_utf8()));
    }

    tokens
}

fn next_significant(tokens: &[(Token, usize, usize)], from: usize) -> Option<usize> {
    (from..tokens.len()).find(|index| !matches!(tokens[*index].0, Token::Space))
}

/// Membungkus tabel pada `FROM` atau `JOIN` dengan subquery tersaring.
fn rewrite(sql: &str, keyword: &str, table: &str, condition: &str) -> String {
    let tokens = tokenize(sql);
    let mut result = String::with_capacity(sql.len() + 64);
    let mut cursor = 0;
    let mut index = 0;

    while index < tokens.len() {
        let (token, start, _) = &tokens[index];
        let is_keyword = matches!(token, Token::Word(word) if word.eq_ignore_ascii_case(keyword));

        if !is_keyword {
            index += 1;
            continue;
        }

        // Pengenal pertama: nama tabel, atau nama skema bila diikuti titik.
        let Some(first) = next_significant(&tokens, index + 1) else {
            index += 1;
            continue;
        };
        let Some(first_name) = tokens[first].0.ident_name() else {
            index += 1;
            continue;
        };
        let first_name = first_name.to_string();

        // Periksa apakah ada awalan skema.
        let after_first = next_significant(&tokens, first + 1);
        let (schema_text, table_index, matched) = match after_first {
            Some(dot_index) if tokens[dot_index].0 == Token::Symbol('.') => {
                let Some(table_at) = next_significant(&tokens, dot_index + 1) else {
                    index += 1;
                    continue;
                };
                let Some(name) = tokens[table_at].0.ident_name() else {
                    index += 1;
                    continue;
                };
                // Teks asli "skema." dipakai ulang apa adanya.
                let schema_raw = &sql[tokens[first].1..tokens[dot_index].2];
                (schema_raw.to_string(), table_at, name.to_string())
            }
            _ => (String::new(), first, first_name.clone()),
        };

        if !matched.eq_ignore_ascii_case(table) {
            index += 1;
            continue;
        }

        // Alias tabel, bila ada. Kata kunci klausa tidak dianggap alias.
        let mut alias_end = tokens[table_index].2;
        let mut alias_text = table.to_string();
        if let Some(next) = next_significant(&tokens, table_index + 1) {
            let mut candidate = next;
            if let Token::Word(word) = &tokens[next].0 {
                if word.eq_ignore_ascii_case("as") {
                    if let Some(after_as) = next_significant(&tokens, next + 1) {
                        candidate = after_as;
                    }
                }
            }
            if let Some(name) = tokens[candidate].0.ident_name() {
                let lower = name.to_lowercase();
                let is_clause = CLAUSE_KEYWORDS.contains(&lower.as_str());
                let is_keyword_word = matches!(&tokens[candidate].0, Token::Word(_)) && is_clause;
                if !is_keyword_word {
                    alias_end = tokens[candidate].2;
                    alias_text = name.to_string();
                }
            }
        }

        result.push_str(&sql[cursor..*start]);
        // Nama tabel pada subquery memakai teks asli agar kutipan tetap benar.
        let table_raw = &sql[tokens[table_index].1..tokens[table_index].2];
        result.push_str(&format!(
            "{keyword} (SELECT * FROM {schema_text}{table_raw} WHERE {condition}) AS {alias_text}"
        ));

        cursor = alias_end;
        // Lanjutkan dari token sesudah alias.
        index = tokens
            .iter()
            .position(|(_, _, end)| *end == alias_end)
            .map(|found| found + 1)
            .unwrap_or(index + 1);
    }

    result.push_str(&sql[cursor..]);
    result
}

/// Menerapkan semua aturan penyaring pada satu perintah SQL.
pub fn apply(sql: &str, filters: &[(String, String)]) -> String {
    let mut current = sql.to_string();
    for (table, condition) in filters {
        if condition.trim().is_empty() {
            continue;
        }
        let clean = table.trim().trim_matches('"');
        if clean.is_empty() {
            continue;
        }
        current = rewrite(&current, "FROM", clean, condition);
        current = rewrite(&current, "JOIN", clean, condition);
    }
    current
}

/// Apakah pengguna bebas dari pembatasan baris pada sumber data ini.
pub fn is_exempt(user: &CurrentUser, added_by: Option<i64>) -> bool {
    if user.is_super_admin {
        return true;
    }
    // Admin yang menambahkan sumber data itu sendiri tidak dibatasi pada sumber itu.
    user.is_admin && added_by == Some(user.id)
}

/// Aturan penyaring yang berlaku bagi pengguna pada sebuah sumber data.
pub async fn load(
    state: &AppState,
    user: &CurrentUser,
    connection_id: i64,
    added_by: Option<i64>,
) -> Result<Vec<(String, String)>, AppError> {
    if is_exempt(user, added_by) {
        return Ok(Vec::new());
    }

    let rows: Vec<(String, Option<String>)> = sqlx::query_as(
        "SELECT table_name, filter_condition
         FROM user_table_filters
         WHERE user_id = $1 AND database_connection_id = $2",
    )
    .bind(user.id)
    .bind(connection_id)
    .fetch_all(&state.db)
    .await?;

    let mut filters = Vec::new();
    for (table, raw) in rows {
        let Some(raw) = raw.filter(|text| !text.trim().is_empty()) else {
            continue;
        };
        let parsed: Value = match serde_json::from_str(&raw) {
            Ok(value) => value,
            Err(_) => continue,
        };
        let Some(items) = parsed.as_array() else {
            continue;
        };
        let rules: Vec<Rule> = items.iter().filter_map(Rule::parse).collect();
        let condition = build_where(&rules);
        if condition.is_empty() {
            continue;
        }
        filters.push((table, condition));
    }

    Ok(filters)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rules(items: Value) -> Vec<Rule> {
        items
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Rule::parse)
            .collect()
    }

    #[test]
    fn klausa_where_dari_satu_aturan() {
        let parsed = rules(json!([{ "column": "kota", "operator": "=", "value": "Bandung" }]));
        assert_eq!(build_where(&parsed), "kota = 'Bandung'");
    }

    #[test]
    fn logika_kedua_menggabungkan_aturan() {
        let parsed = rules(json!([
            { "column": "kota", "operator": "=", "value": "Bandung" },
            { "column": "aktif", "operator": "=", "value": "1", "logic": "OR" }
        ]));
        assert_eq!(build_where(&parsed), "kota = 'Bandung' OR aktif = '1'");
    }

    #[test]
    fn nilai_kata_berbahaya_dibuang() {
        let parsed = rules(json!([
            { "column": "kota", "operator": "=", "value": "x'; drop table pelanggan" }
        ]));
        assert!(parsed.is_empty());
    }

    #[test]
    fn operator_liar_kembali_ke_sama_dengan() {
        let parsed = rules(json!([
            { "column": "kota", "value": "Bandung", "operator": "; DROP" }
        ]));
        assert_eq!(parsed[0].operator, "=");
    }

    #[test]
    fn operator_in_memecah_daftar() {
        let parsed = rules(json!([
            { "column": "kota", "operator": "IN", "value": "Bandung, \"Bogor\"" }
        ]));
        assert_eq!(build_where(&parsed), "kota IN ('Bandung', 'Bogor')");
    }

    #[test]
    fn from_dibungkus_subquery() {
        let sql = "SELECT * FROM pesanan WHERE total > 10";
        let out = apply(sql, &[("pesanan".into(), "kota = 'Bandung'".into())]);
        assert_eq!(
            out,
            "SELECT * FROM (SELECT * FROM pesanan WHERE kota = 'Bandung') AS pesanan WHERE total > 10"
        );
    }

    #[test]
    fn join_dengan_alias_dibungkus() {
        let sql = "SELECT * FROM a JOIN pesanan p ON p.a_id = a.id";
        let out = apply(sql, &[("pesanan".into(), "kota = 'Bandung'".into())]);
        assert_eq!(
            out,
            "SELECT * FROM a JOIN (SELECT * FROM pesanan WHERE kota = 'Bandung') AS p ON p.a_id = a.id"
        );
    }

    #[test]
    fn awalan_skema_dipertahankan() {
        let sql = "SELECT * FROM public.pesanan";
        let out = apply(sql, &[("pesanan".into(), "kota = 'Bandung'".into())]);
        assert_eq!(
            out,
            "SELECT * FROM (SELECT * FROM public.pesanan WHERE kota = 'Bandung') AS pesanan"
        );
    }

    #[test]
    fn kata_kunci_klausa_bukan_alias() {
        let sql = "SELECT * FROM pesanan WHERE aktif = 1";
        let out = apply(sql, &[("pesanan".into(), "kota = 'Bandung'".into())]);
        assert!(out.contains("AS pesanan WHERE aktif = 1"));
    }

    #[test]
    fn tabel_lain_tidak_ikut_disaring() {
        let sql = "SELECT * FROM pelanggan";
        let out = apply(sql, &[("pesanan".into(), "kota = 'Bandung'".into())]);
        assert_eq!(out, sql);
    }

    #[test]
    fn nama_berkutip_tetap_dikenali() {
        let sql = "SELECT * FROM \"pesanan\"";
        let out = apply(sql, &[("pesanan".into(), "kota = 'Bandung'".into())]);
        assert!(out.starts_with("SELECT * FROM (SELECT * FROM \"pesanan\""));
    }
}
