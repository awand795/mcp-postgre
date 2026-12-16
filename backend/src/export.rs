//! Unduhan tabel jawaban sebagai berkas Excel dan PDF.
//!
//! Padanan `AgenticChatbotController::exportExcel` / `exportPdf` beserta
//! `App\Exports\ChatTableExport` dan tampilan `exports.pdf-table` pada aplikasi lama:
//! judul di atas, keterangan waktu, lalu tabel dengan kepala berwarna.

use axum::{
    body::Body,
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use chrono::Local;
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};
use serde::Deserialize;
use serde_json::Value;

use crate::error::AppError;

/// Batas baris untuk PDF, sama seperti aplikasi lama.
const PDF_ROW_LIMIT: usize = 1500;

#[derive(Debug, Deserialize)]
pub struct ExportPayload {
    #[serde(default)]
    pub headers: Vec<String>,
    #[serde(default)]
    pub rows: Vec<Value>,
    pub title: Option<String>,
    #[serde(default, alias = "currencyColumns")]
    pub currency_columns: Vec<String>,
    pub filename: Option<String>,
    /// Diterima agar bentuk permintaan tetap sama; tidak dipakai karena
    /// jawaban di aplikasi ini tidak memuat grafik.
    #[serde(default)]
    pub chart_info: Option<Value>,
}

/// Membaca satu baris menjadi daftar nilai, seperti `array_values` di aplikasi lama.
fn normalize_rows(rows: &[Value]) -> Vec<Vec<Value>> {
    rows.iter()
        .map(|row| match row {
            Value::Array(items) => items.clone(),
            Value::Object(map) => map.values().cloned().collect(),
            other => vec![other.clone()],
        })
        .collect()
}

/// Ubah "nama_cabang" menjadi "Nama Cabang".
fn humanize(header: &str) -> String {
    let replaced = header.replace(['_', '-'], " ");
    replaced
        .split_whitespace()
        .map(|word| {
            let mut chars = word.chars();
            match chars.next() {
                Some(first) => {
                    let mut out = first.to_uppercase().to_string();
                    out.push_str(&chars.as_str().to_lowercase());
                    out
                }
                None => String::new(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

/// Bentuk baku label untuk mencocokkan kolom uang, seperti `normalizeLabel`.
fn normalize_label(label: &str) -> String {
    let mut out = String::new();
    let mut last_underscore = false;
    for ch in label.to_lowercase().chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch);
            last_underscore = false;
        } else if (ch.is_whitespace() || ch == '_') && !last_underscore && !out.is_empty() {
            out.push('_');
            last_underscore = true;
        }
    }
    out.trim_matches('_').to_string()
}

fn is_currency(header: &str, currency: &[String]) -> bool {
    if currency.is_empty() {
        return false;
    }
    let normalized = normalize_label(header);
    currency.iter().any(|candidate| {
        !candidate.is_empty()
            && (normalized == *candidate
                || normalized.contains(candidate.as_str())
                || candidate.contains(&normalized))
    })
}

/// Jenis kolom: `currency`, `number`, atau `text`.
fn column_kind(header: &str, currency: &[String]) -> &'static str {
    if is_currency(header, currency) {
        return "currency";
    }
    let lowered = header.trim().to_lowercase();
    if matches!(lowered.as_str(), "qty" | "jumlah" | "count" | "no" | "no.") {
        return "number";
    }
    "text"
}

/// Kolom yang sebaiknya diperlakukan sebagai teks walau berisi angka.
fn prefer_text(header: &str) -> bool {
    let lowered = header.to_lowercase();
    if lowered == "id" || lowered == "no" {
        return true;
    }
    [
        "telepon", "phone", "nik", "faktur", "polis", "rangka", "mesin", "periode", "bulan",
        "tahun", "nama", "alamat", "cabang", "merek", "model", "tipe", "kode", "sku", "ref",
    ]
    .iter()
    .any(|needle| lowered.contains(needle))
}

/// Angka dengan pemisah ribuan titik: 5500000 -> "5.500.000".
fn thousand(value: f64) -> String {
    let rounded = value.round();
    let negative = rounded < 0.0;
    let digits = format!("{:.0}", rounded.abs());
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push('.');
        }
        out.push(ch);
    }
    if negative {
        format!("-{out}")
    } else {
        out
    }
}

fn as_number(value: &Value) -> Option<f64> {
    match value {
        Value::Number(number) => number.as_f64(),
        Value::String(text) => {
            let cleaned = text
                .replace("Rp", "")
                .replace(' ', "")
                .replace('.', "")
                .replace(',', ".");
            cleaned.trim().parse::<f64>().ok()
        }
        _ => None,
    }
}

fn cell_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Bool(flag) => if *flag { "Ya" } else { "Tidak" }.to_string(),
        Value::Number(number) => number.to_string(),
        Value::Array(_) | Value::Object(_) => value.to_string(),
    }
}

/// Nama berkas bawaan bila klien tidak menyebutkan, `export-YYYYMMDD-HHMMSS.ext`.
fn default_filename(extension: &str) -> String {
    format!("export-{}.{extension}", Local::now().format("%Y%m%d-%H%M%S"))
}

fn validated(payload: &ExportPayload) -> Result<Vec<Vec<Value>>, AppError> {
    if payload.headers.is_empty() {
        return Err(AppError::BadRequest("Judul kolom wajib diisi.".into()));
    }
    if payload.rows.is_empty() {
        return Err(AppError::BadRequest("Baris data wajib diisi.".into()));
    }
    if let Some(title) = payload.title.as_deref() {
        if title.chars().count() > 100 {
            return Err(AppError::BadRequest(
                "Judul maksimal 100 karakter.".into(),
            ));
        }
    }
    Ok(normalize_rows(&payload.rows))
}

fn download(body: Vec<u8>, content_type: &str, filename: &str) -> Response {
    let safe: String = filename
        .chars()
        .map(|ch| if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '-' | '_') { ch } else { '-' })
        .collect();
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type)
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{safe}\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(body))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

/// `POST /chat/export/excel`
pub async fn export_excel(Json(payload): Json<ExportPayload>) -> Result<Response, AppError> {
    let rows = validated(&payload)?;
    let title = payload
        .title
        .clone()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "Data Ekspor".to_string());
    let filename = payload
        .filename
        .clone()
        .unwrap_or_else(|| default_filename("xlsx"));

    let bytes = build_excel(
        &payload.headers,
        &rows,
        &title,
        &payload.currency_columns,
        payload.chart_info.is_some(),
    )
    .map_err(|err| AppError::Internal(err.to_string()))?;

    Ok(download(
        bytes,
        "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        &filename,
    ))
}

/// `POST /chat/export/pdf`
pub async fn export_pdf(Json(payload): Json<ExportPayload>) -> Result<Response, AppError> {
    let rows = validated(&payload)?;

    if rows.len() > PDF_ROW_LIMIT {
        return Err(AppError::BadRequest(format!(
            "Data terlalu besar untuk format PDF ({} baris). Maksimal 1.500 baris. \
             Silakan gunakan Export Excel untuk mengunduh data sebesar ini.",
            rows.len()
        )));
    }

    let title = payload
        .title
        .clone()
        .filter(|text| !text.trim().is_empty())
        .unwrap_or_else(|| "Data Ekspor".to_string());
    let filename = payload
        .filename
        .clone()
        .unwrap_or_else(|| default_filename("pdf"));

    let bytes = build_pdf(&payload.headers, &rows, &title, &payload.currency_columns);

    Ok(download(bytes, "application/pdf", &filename))
}

fn build_excel(
    headers: &[String],
    rows: &[Vec<Value>],
    title: &str,
    currency: &[String],
    has_chart: bool,
) -> Result<Vec<u8>, rust_xlsxwriter::XlsxError> {
    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();

    // Judul lembar dipotong 31 karakter, batas nama lembar Excel.
    let sheet_name: String = title.chars().take(31).collect();
    sheet.set_name(if sheet_name.trim().is_empty() {
        "Data"
    } else {
        &sheet_name
    })?;

    let title_format = Format::new()
        .set_font_name("Segoe UI")
        .set_font_size(14)
        .set_bold()
        .set_font_color(Color::RGB(0x8A1C14));

    let meta_format = Format::new()
        .set_font_name("Segoe UI")
        .set_font_size(10)
        .set_font_color(Color::RGB(0x66_66_66));

    // Tata letak mengikuti aplikasi lama: judul di A1, tanggal di A2,
    // kepala tabel di baris ke-4 (atau ke-28 bila ada grafik).
    let start_row: u32 = if has_chart { 27 } else { 3 };

    sheet.write_string_with_format(0, 0, title, &title_format)?;
    sheet.write_string_with_format(
        1,
        0,
        &Local::now().format("%d %b %Y %H:%M").to_string(),
        &meta_format,
    )?;

    let header_format = Format::new()
        .set_font_name("Segoe UI")
        .set_font_size(11)
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x8A1C14))
        .set_align(FormatAlign::VerticalCenter);

    for (index, header) in headers.iter().enumerate() {
        sheet.write_string_with_format(start_row, index as u16, &humanize(header), &header_format)?;
    }
    sheet.set_row_height(start_row, 28)?;

    let normalized_currency: Vec<String> = currency.iter().map(|item| normalize_label(item)).collect();

    for (row_index, row) in rows.iter().enumerate() {
        let target = start_row + 1 + row_index as u32;
        for (col_index, cell) in row.iter().enumerate().take(headers.len()) {
            let header = headers.get(col_index).map(String::as_str).unwrap_or("");
            let kind = column_kind(header, &normalized_currency);

            let format = if kind == "currency" {
                Format::new()
                    .set_font_name("Segoe UI")
                    .set_num_format("\"Rp\" #,##0")
            } else if prefer_text(header) {
                Format::new()
                    .set_font_name("Segoe UI")
                    .set_num_format("@")
            } else {
                Format::new()
                    .set_font_name("Segoe UI")
                    .set_num_format("#,##0")
            };

            match as_number(cell) {
                // Angka tetap disimpan sebagai angka, kecuali kolom yang memang
                // berisi kode (ID, telepon, faktur) agar nol di depan tidak hilang.
                Some(number) if !prefer_text(header) => {
                    sheet.write_number_with_format(target, col_index as u16, number, &format)?;
                }
                _ => {
                    sheet.write_string_with_format(
                        target,
                        col_index as u16,
                        &cell_text(cell),
                        &format,
                    )?;
                }
            }
        }
    }

    // Lebar kolom mengikuti isi terpanjang agar langsung terbaca.
    for col_index in 0..headers.len() {
        let mut widest = humanize(&headers[col_index]).chars().count();
        for row in rows {
            if let Some(cell) = row.get(col_index) {
                let length = cell_text(cell).chars().count();
                if length > widest {
                    widest = length;
                }
            }
        }
        let width = (widest as f64 + 2.0).clamp(10.0, 48.0);
        sheet.set_column_width(col_index as u16, width)?;
    }

    workbook.save_to_buffer()
}

// ---------------------------------------------------------------------------
// PDF
// ---------------------------------------------------------------------------

const PAGE_HEIGHT: f64 = 595.0;
const MARGIN: f64 = 28.0;

/// Menulis teks ke aliran isi PDF dengan aman.
fn pdf_text_escape(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        match ch {
            '(' => out.push_str("\\("),
            ')' => out.push_str("\\)"),
            '\\' => out.push_str("\\\\"),
            '\n' | '\r' => out.push(' '),
            _ => {
                let code = ch as u32;
                if (32..=255).contains(&code) {
                    out.push(ch);
                } else if ch == '•' {
                    out.push('-');
                } else if ch == '—' || ch == '–' {
                    out.push('-');
                } else if ch == '…' {
                    out.push_str("...");
                } else {
                    out.push('?');
                }
            }
        }
    }
    out
}

/// Perkiraan lebar teks Helvetica, cukup untuk memotong kolom.
fn text_width(text: &str, size: f64) -> f64 {
    text.chars()
        .map(|ch| match ch {
            'i' | 'l' | 'j' | '.' | ',' | ':' | ';' | '\'' | '|' => 0.28,
            'f' | 't' | 'r' | '(' | ')' | '-' | '[' | ']' => 0.36,
            'm' | 'w' | 'M' | 'W' => 0.86,
            'A'..='Z' => 0.66,
            '0'..='9' => 0.55,
            _ => 0.5,
        })
        .sum::<f64>()
        * size
}

fn fit(text: &str, width: f64, size: f64) -> String {
    if text_width(text, size) <= width {
        return text.to_string();
    }
    let mut out = String::new();
    let mut used = 0.0;
    for ch in text.chars() {
        let advance = text_width(&ch.to_string(), size);
        if used + advance > width - text_width("...", size) {
            break;
        }
        out.push(ch);
        used += advance;
    }
    format!("{}...", out.trim_end())
}

fn build_pdf(headers: &[String], rows: &[Vec<Value>], title: &str, currency: &[String]) -> Vec<u8> {
    let columns = headers.len().max(1);
    let width = (842.0_f64).max(columns as f64 * 130.0);
    let usable = width - MARGIN * 2.0;

    // Setiap kolom mendapat lebar yang sama, minimal cukup untuk dua kata.
    let column_width = usable / columns as f64;

    let header_size = (16.0 - columns as f64 * 0.3).clamp(10.0, 14.0);
    let body_size = 9.0;

    let normalized_currency: Vec<String> = currency.iter().map(|item| normalize_label(item)).collect();
    let kinds: Vec<&str> = headers
        .iter()
        .map(|header| column_kind(header, &normalized_currency))
        .collect();

    // Baris yang sudah diformat sesuai jenis kolom, dipotong selebar kolomnya.
    let body: Vec<Vec<String>> = rows
        .iter()
        .map(|row| {
            (0..columns)
                .map(|index| {
                    let cell = row.get(index).cloned().unwrap_or(Value::Null);
                    let raw = match kinds[index] {
                        "currency" => match as_number(&cell) {
                            Some(number) => format!("Rp {}", thousand(number)),
                            None => cell_text(&cell),
                        },
                        "number" => match as_number(&cell) {
                            Some(number) => thousand(number),
                            None => cell_text(&cell),
                        },
                        _ => cell_text(&cell),
                    };
                    fit(&raw.replace('\n', " "), column_width - 10.0, body_size)
                })
                .collect()
        })
        .collect();

    // Baris tinggi 14pt; sisakan ruang untuk judul, keterangan, dan kepala tabel.
    let first_page_rows = ((PAGE_HEIGHT - MARGIN * 2.0 - 74.0) / 14.0).floor().max(1.0) as usize;
    let next_page_rows = ((PAGE_HEIGHT - MARGIN * 2.0 - 34.0) / 14.0).floor().max(1.0) as usize;

    let mut pages: Vec<Vec<Vec<String>>> = Vec::new();
    if body.is_empty() {
        pages.push(Vec::new());
    } else {
        let mut index = 0usize;
        while index < body.len() {
            let take = if pages.is_empty() {
                first_page_rows
            } else {
                next_page_rows
            };
            let end = (index + take).min(body.len());
            pages.push(body[index..end].to_vec());
            index = end;
        }
    }

    let mut streams: Vec<String> = Vec::new();
    let total_pages = pages.len();

    for (page_index, page_rows) in pages.iter().enumerate() {
        let mut stream = String::new();
        let mut y = PAGE_HEIGHT - MARGIN;

        if page_index == 0 {
            // Judul di tengah, lalu keterangan jumlah baris dan kolom.
            let title_text = fit(title, usable, header_size);
            let title_x = (width - text_width(&title_text, header_size)) / 2.0;
            stream.push_str(&format!(
                "0.83 0.17 0.17 rg BT /F2 {header_size} Tf {title_x:.2} {:.2} Td ({}) Tj ET\n",
                y - header_size,
                pdf_text_escape(&title_text)
            ));
            y -= header_size + 6.0;

            let meta = format!(
                "{}  -  {} Baris  -  {columns} Kolom",
                Local::now().format("%d %b %Y %H:%M"),
                rows.len()
            );
            let meta_size = body_size;
            let meta_x = (width - text_width(&meta, meta_size)) / 2.0;
            stream.push_str(&format!(
                "0.4 0.4 0.4 rg BT /F1 {meta_size} Tf {meta_x:.2} {:.2} Td ({}) Tj ET\n",
                y - meta_size,
                pdf_text_escape(&meta)
            ));
            y -= meta_size + 8.0;

            // Garis pemisah merah di bawah judul.
            stream.push_str(&format!(
                "0.83 0.17 0.17 RG 1.2 w {MARGIN:.2} {y:.2} m {:.2} {y:.2} l S\n",
                width - MARGIN
            ));
            y -= 10.0;
        } else {
            // Halaman lanjutan: ulangi kepala tabel agar tetap terbaca.
            stream.push_str(&format!(
                "0.4 0.4 0.4 rg BT /F1 9 Tf {MARGIN:.2} {:.2} Td ({}) Tj ET\n",
                y - 9.0,
                pdf_text_escape(&format!("{} (lanjutan)", title))
            ));
            y -= 22.0;
        }

        // Kepala tabel berlatar merah dengan teks putih.
        let header_height = 18.0;
        stream.push_str(&format!(
            "0.776 0.157 0.157 rg {MARGIN:.2} {:.2} {usable:.2} {header_height:.2} re f\n",
            y - header_height
        ));
        for (index, header) in headers.iter().enumerate() {
            let x = MARGIN + index as f64 * column_width;
            let label = fit(&humanize(header), column_width - 10.0, body_size);
            let centered = x + (column_width - text_width(&label, body_size)) / 2.0;
            stream.push_str(&format!(
                "1 1 1 rg BT /F2 {body_size} Tf {centered:.2} {:.2} Td ({}) Tj ET\n",
                y - header_height + 5.5,
                pdf_text_escape(&label)
            ));
        }
        y -= header_height;

        // Isi tabel dengan baris selang-seling.
        for (row_index, row) in page_rows.iter().enumerate() {
            if row_index % 2 == 1 {
                stream.push_str(&format!(
                    "0.98 0.98 0.98 rg {MARGIN:.2} {:.2} {usable:.2} 14 re f\n",
                    y - 14.0
                ));
            }
            for (index, cell) in row.iter().enumerate() {
                let x = MARGIN + index as f64 * column_width;
                let right_aligned = matches!(kinds[index], "currency" | "number");
                let cell_x = if right_aligned {
                    x + column_width - 5.0 - text_width(cell, body_size)
                } else {
                    x + 5.0
                };
                stream.push_str(&format!(
                    "0.1 0.1 0.1 rg BT /F1 {body_size} Tf {cell_x:.2} {:.2} Td ({}) Tj ET\n",
                    y - 10.0,
                    pdf_text_escape(cell)
                ));
            }
            stream.push_str(&format!(
                "0.87 0.87 0.87 RG 0.4 w {MARGIN:.2} {:.2} m {:.2} {:.2} l S\n",
                y - 14.0,
                width - MARGIN,
                y - 14.0
            ));
            y -= 14.0;
        }

        if page_rows.is_empty() {
            stream.push_str(&format!(
                "0.6 0.6 0.6 rg BT /F1 10 Tf {:.2} {:.2} Td (Tidak ada data untuk ditampilkan) Tj ET\n",
                MARGIN + usable / 3.0,
                y - 30.0
            ));
        }

        // Kaki halaman.
        let footer = format!(
            "Dihasilkan oleh darkotech AI  -  {}  -  Total: {} Baris  -  Halaman {}/{}",
            Local::now().format("%Y"),
            rows.len(),
            page_index + 1,
            total_pages
        );
        let footer_x = (width - text_width(&footer, 8.0)) / 2.0;
        stream.push_str(&format!(
            "0.66 0.66 0.66 rg BT /F1 8 Tf {footer_x:.2} {:.2} Td ({}) Tj ET\n",
            MARGIN + 4.0,
            pdf_text_escape(&footer)
        ));

        streams.push(stream);
    }

    assemble_pdf(&streams, width, PAGE_HEIGHT)
}

/// Menyusun objek PDF beserta tabel silangnya.
fn assemble_pdf(streams: &[String], width: f64, height: f64) -> Vec<u8> {
    let page_count = streams.len();
    let mut objects: Vec<String> = Vec::new();

    // 1: katalog, 2: daftar halaman, 3: Helvetica, 4: Helvetica-Bold.
    objects.push("<< /Type /Catalog /Pages 2 0 R >>".to_string());

    let kids: Vec<String> = (0..page_count)
        .map(|index| format!("{} 0 R", 5 + index * 2))
        .collect();
    objects.push(format!(
        "<< /Type /Pages /Kids [{}] /Count {page_count} >>",
        kids.join(" ")
    ));
    objects.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>"
            .to_string(),
    );
    objects.push(
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>"
            .to_string(),
    );

    for (index, stream) in streams.iter().enumerate() {
        let content_number = 5 + index * 2 + 1;
        objects.push(format!(
            "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {width:.2} {height:.2}] \
             /Resources << /Font << /F1 3 0 R /F2 4 0 R >> >> /Contents {content_number} 0 R >>"
        ));
        objects.push(format!(
            "<< /Length {} >>\nstream\n{}\nendstream",
            stream.len(),
            stream
        ));
    }

    let mut out: Vec<u8> = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets: Vec<usize> = Vec::with_capacity(objects.len());

    for (index, body) in objects.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n{}\nendobj\n", index + 1, body).as_bytes());
    }

    let xref_start = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1).as_bytes());
    for offset in &offsets {
        out.extend_from_slice(format!("{offset:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(
        format!(
            "trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref_start}\n%%EOF\n",
            objects.len() + 1
        )
        .as_bytes(),
    );

    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn label_manusiawi_mengganti_garis_bawah() {
        assert_eq!(humanize("nama_cabang"), "Nama Cabang");
        assert_eq!(humanize("total-netto"), "Total Netto");
    }

    #[test]
    fn label_baku_untuk_kolom_uang() {
        assert_eq!(normalize_label("Total Netto (Rp)"), "total_netto_rp");
        assert_eq!(normalize_label("  GPN "), "gpn");
    }

    #[test]
    fn kolom_uang_dikenali_cocok_sebagian() {
        let currency = vec![normalize_label("Total Netto")];
        assert!(is_currency("Total Netto (Rp)", &currency));
        assert!(!is_currency("Nama Pelanggan", &currency));
    }

    #[test]
    fn angka_memakai_pemisah_ribuan() {
        assert_eq!(thousand(5_500_000.0), "5.500.000");
        assert_eq!(thousand(999.0), "999");
        assert_eq!(thousand(-1_250.0), "-1.250");
    }

    #[test]
    fn jenis_kolom_mengikuti_aplikasi_lama() {
        let kosong: Vec<String> = Vec::new();
        assert_eq!(column_kind("jumlah", &kosong), "number");
        assert_eq!(column_kind("No.", &kosong), "number");
        assert_eq!(column_kind("keterangan", &kosong), "text");
    }

    #[test]
    fn pdf_terbentuk_dengan_kepala_benar() {
        let headers = vec!["nama".to_string(), "total".to_string()];
        let rows = vec![vec![Value::String("Budi".into()), Value::Number(1500.into())]];
        let bytes = build_pdf(&headers, &rows, "Penjualan", &vec!["total".to_string()]);
        let text = String::from_utf8_lossy(&bytes);
        assert!(text.starts_with("%PDF-1.4"));
        assert!(text.contains("%%EOF"));
        assert!(text.contains("Penjualan"));
        assert!(text.contains("Rp 1.500"));
    }

    #[test]
    fn excel_terbentuk() {
        let headers = vec!["nama".to_string()];
        let rows = vec![vec![Value::String("Budi".into())]];
        let bytes = build_excel(&headers, &rows, "Data", &[], false).expect("excel");
        // Berkas xlsx adalah arsip zip.
        assert_eq!(&bytes[..2], b"PK");
    }
}
