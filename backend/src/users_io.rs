//! Ekspor, template, dan impor pengguna Excel (padanan `UsersExport`/`UserImport`).

use axum::{
    body::Body,
    extract::{Multipart, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use calamine::{open_workbook_auto_from_rs, Data, Reader};
use rust_xlsxwriter::{Color, Format, FormatAlign, Workbook};
use serde_json::{json, Value};

use crate::auth::CurrentUser;
use crate::error::AppError;
use crate::state::AppState;

fn download(bytes: Vec<u8>, filename: &str) -> Response {
    Response::builder()
        .status(StatusCode::OK)
        .header(
            header::CONTENT_TYPE,
            "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet",
        )
        .header(
            header::CONTENT_DISPOSITION,
            format!("attachment; filename=\"{filename}\""),
        )
        .header(header::CACHE_CONTROL, "no-store")
        .body(Body::from(bytes))
        .unwrap_or_else(|_| StatusCode::INTERNAL_SERVER_ERROR.into_response())
}

fn header_format() -> Format {
    Format::new()
        .set_bold()
        .set_font_color(Color::White)
        .set_background_color(Color::RGB(0x4F46E5))
        .set_align(FormatAlign::Center)
        .set_align(FormatAlign::VerticalCenter)
}

fn set_widths(sheet: &mut rust_xlsxwriter::Worksheet, count: u16) -> Result<(), AppError> {
    for col in 0..count {
        sheet.set_column_width(col, 24).map_err(|e| AppError::Internal(e.to_string()))?;
    }
    Ok(())
}

/// `GET /admin/users/export`
pub async fn export_users(
    State(state): State<AppState>,
    current: CurrentUser,
) -> Result<Response, AppError> {
    current.require_admin()?;

    let rows: Vec<(i64, String, String, Option<String>, bool, Option<chrono::NaiveDateTime>)> =
        sqlx::query_as(
            "SELECT u.id, u.name, u.email, r.name, u.is_admin, u.created_at
             FROM users u
             LEFT JOIN roles r ON r.id = u.role
             WHERE ($1::bool OR u.added_by = $2
                    OR EXISTS (SELECT 1 FROM user_managers m
                               WHERE m.user_id = u.id AND m.admin_id = $2))
             ORDER BY u.id",
        )
        .bind(current.is_super_admin)
        .bind(current.id)
        .fetch_all(&state.db)
        .await?;

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Users").map_err(|e| AppError::Internal(e.to_string()))?;

    let headings = ["ID", "Name", "Email", "Role", "Is Admin", "Created At"];
    let fmt = header_format();
    for (col, heading) in headings.iter().enumerate() {
        sheet
            .write_string_with_format(0, col as u16, *heading, &fmt)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }
    sheet.set_row_height(0, 24).map_err(|e| AppError::Internal(e.to_string()))?;

    for (index, (id, name, email, role, is_admin, created_at)) in rows.iter().enumerate() {
        let row = (index + 1) as u32;
        sheet.write_number(row, 0, *id as f64).map_err(|e| AppError::Internal(e.to_string()))?;
        sheet.write_string(row, 1, name).map_err(|e| AppError::Internal(e.to_string()))?;
        sheet.write_string(row, 2, email).map_err(|e| AppError::Internal(e.to_string()))?;
        sheet
            .write_string(row, 3, role.as_deref().unwrap_or("No Role"))
            .map_err(|e| AppError::Internal(e.to_string()))?;
        sheet
            .write_string(row, 4, if *is_admin { "Yes" } else { "No" })
            .map_err(|e| AppError::Internal(e.to_string()))?;
        sheet
            .write_string(
                row,
                5,
                created_at.map(|value| value.to_string()).unwrap_or_default().as_str(),
            )
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }

    set_widths(sheet, 6)?;
    let bytes = workbook.save_to_buffer().map_err(|e| AppError::Internal(e.to_string()))?;
    let date = chrono::Local::now().format("%Y-%m-%d");
    Ok(download(bytes, &format!("users-{date}.xlsx")))
}

/// `GET /admin/users/template`
pub async fn user_template(current: CurrentUser) -> Result<Response, AppError> {
    current.require_admin()?;

    let mut workbook = Workbook::new();
    let sheet = workbook.add_worksheet();
    sheet.set_name("Template").map_err(|e| AppError::Internal(e.to_string()))?;

    let headings = [
        "Name",
        "Email",
        "Password",
        "Role (ID or Name)",
        "Is Admin (Yes/No)",
    ];
    let fmt = header_format();
    for (col, heading) in headings.iter().enumerate() {
        sheet
            .write_string_with_format(0, col as u16, *heading, &fmt)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }
    sheet.set_row_height(0, 24).map_err(|e| AppError::Internal(e.to_string()))?;

    let samples = [
        ["John Doe", "john@example.com", "password123", "1", "No"],
        ["Jane Smith", "jane@example.com", "password123", "Admin", "Yes"],
    ];
    for (row_offset, sample) in samples.iter().enumerate() {
        for (col, value) in sample.iter().enumerate() {
            sheet
                .write_string((row_offset + 1) as u32, col as u16, *value)
                .map_err(|e| AppError::Internal(e.to_string()))?;
        }
    }

    sheet
        .write_string(6, 0, "Instructions:")
        .map_err(|e| AppError::Internal(e.to_string()))?;
    let instructions = [
        "1. Fill in Name (required)",
        "2. Fill in Email (required, must be unique)",
        "3. Fill in Password (optional, defaults to a random password if empty)",
        "4. Fill in Role (optional, can be Role ID or Role Name)",
        "5. Fill in Is Admin (optional, use Yes/No or 1/0)",
    ];
    for (index, line) in instructions.iter().enumerate() {
        sheet
            .write_string((7 + index) as u32, 0, *line)
            .map_err(|e| AppError::Internal(e.to_string()))?;
    }
    sheet
        .write_string(13, 0, "Note: Do not modify the header row (row 1).")
        .map_err(|e| AppError::Internal(e.to_string()))?;

    set_widths(sheet, 5)?;
    let bytes = workbook.save_to_buffer().map_err(|e| AppError::Internal(e.to_string()))?;
    Ok(download(bytes, "user-template.xlsx"))
}

fn parse_csv(bytes: &[u8]) -> Vec<Vec<String>> {
    let text = String::from_utf8_lossy(bytes);
    text.lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| {
            line.split(',')
                .map(|cell| cell.trim().trim_matches('"').to_string())
                .collect()
        })
        .collect()
}

fn parse_xlsx(bytes: Vec<u8>) -> Result<Vec<Vec<String>>, AppError> {
    let cursor = std::io::Cursor::new(bytes);
    let mut workbook = open_workbook_auto_from_rs(cursor)
        .map_err(|err| AppError::BadRequest(format!("Berkas Excel tidak bisa dibaca: {err}")))?;
    let range = workbook
        .worksheet_range_at(0)
        .ok_or_else(|| AppError::BadRequest("Berkas Excel tidak memiliki lembar.".into()))?
        .map_err(|err| AppError::BadRequest(format!("Lembar Excel gagal dibaca: {err}")))?;

    let rows = range
        .rows()
        .map(|row| {
            row.iter()
                .map(|cell| match cell {
                    Data::String(value) => value.trim().to_string(),
                    Data::Float(value) => {
                        if value.fract() == 0.0 {
                            format!("{}", *value as i64)
                        } else {
                            value.to_string()
                        }
                    }
                    Data::Int(value) => value.to_string(),
                    Data::Bool(value) => value.to_string(),
                    Data::DateTime(value) => value.to_string(),
                    Data::DateTimeIso(value) => value.to_string(),
                    Data::DurationIso(value) => value.to_string(),
                    Data::Empty | Data::Error(_) => String::new(),
                })
                .collect::<Vec<String>>()
        })
        .filter(|row| row.iter().any(|cell| !cell.trim().is_empty()))
        .collect();
    Ok(rows)
}

/// `POST /admin/users/import`
pub async fn import_users(
    State(state): State<AppState>,
    current: CurrentUser,
    mut multipart: Multipart,
) -> Result<Json<Value>, AppError> {
    current.require_admin()?;

    let mut file_bytes: Option<Vec<u8>> = None;
    let mut file_name = String::new();
    while let Some(field) = multipart
        .next_field()
        .await
        .map_err(|err| AppError::BadRequest(format!("Unggahan tidak valid: {err}")))?
    {
        if field.name() == Some("file") {
            file_name = field.file_name().unwrap_or_default().to_string();
            file_bytes = Some(
                field
                    .bytes()
                    .await
                    .map_err(|err| AppError::BadRequest(format!("Berkas gagal dibaca: {err}")))?
                    .to_vec(),
            );
        }
    }

    let Some(bytes) = file_bytes else {
        return Err(AppError::BadRequest("Berkas wajib dipilih.".into()));
    };
    if bytes.len() > 10 * 1024 * 1024 {
        return Err(AppError::BadRequest("Ukuran berkas maksimal 10 MB.".into()));
    }

    let lowered = file_name.to_lowercase();
    let rows = if lowered.ends_with(".csv") {
        parse_csv(&bytes)
    } else if lowered.ends_with(".xlsx") || lowered.ends_with(".xls") {
        parse_xlsx(bytes)?
    } else {
        return Err(AppError::BadRequest(
            "Format berkas harus xlsx, xls, atau csv.".into(),
        ));
    };

    if rows.len() < 2 {
        return Err(AppError::BadRequest(
            "Berkas tidak memiliki baris data pengguna.".into(),
        ));
    }

    let header: Vec<String> = rows[0]
        .iter()
        .map(|cell| cell.trim().to_lowercase())
        .collect();
    let find = |needle: &str| header.iter().position(|cell| cell.contains(needle));

    let name_col = find("name");
    let email_col = find("email");
    let password_col = find("password");
    let role_col = find("role");
    let admin_col = find("admin");
    if name_col.is_none() || email_col.is_none() {
        return Err(AppError::BadRequest(
            "Kolom Name dan Email wajib ada pada baris judul.".into(),
        ));
    }

    let roles: Vec<(i64, String)> = sqlx::query_as("SELECT id, name FROM roles ORDER BY id")
        .fetch_all(&state.db)
        .await?;

    let mut errors: Vec<String> = Vec::new();
    let mut imported = 0usize;

    for (index, row) in rows.iter().enumerate().skip(1) {
        let line = index + 1;
        let cell = |col: Option<usize>| {
            col.and_then(|at| row.get(at))
                .map(|value| value.trim().to_string())
                .unwrap_or_default()
        };

        let name = cell(name_col);
        let email = cell(email_col).to_lowercase();
        let password = cell(password_col);
        let role_text = cell(role_col);
        let admin_text = cell(admin_col).to_lowercase();

        if name.is_empty() {
            errors.push(format!("Baris {line}: Nama wajib diisi."));
            continue;
        }
        if email.is_empty() || !email.contains('@') {
            errors.push(format!("Baris {line}: Format email tidak valid."));
            continue;
        }

        let exists: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM users WHERE lower(email) = $1")
                .bind(&email)
                .fetch_optional(&state.db)
                .await?;
        if exists.is_some() {
            errors.push(format!("Baris {line}: Email sudah terdaftar."));
            continue;
        }

        let role_id = if role_text.is_empty() {
            roles.first().map(|(id, _)| *id)
        } else if let Ok(id) = role_text.parse::<i64>() {
            roles
                .iter()
                .find(|(role_id, _)| *role_id == id)
                .or_else(|| roles.iter().find(|(_, name)| name.eq_ignore_ascii_case(&role_text)))
                .map(|(id, _)| *id)
                .or_else(|| roles.first().map(|(id, _)| *id))
        } else {
            roles
                .iter()
                .find(|(_, name)| name.eq_ignore_ascii_case(&role_text))
                .or_else(|| roles.first())
                .map(|(id, _)| *id)
        };

        let plain = if password.is_empty() {
            crate::auth::new_api_token().chars().take(12).collect::<String>()
        } else {
            password
        };
        let hashed = crate::auth::hash_password(&plain)?;
        let is_admin = matches!(admin_text.as_str(), "1" | "yes" | "true" | "ya");

        sqlx::query(
            "INSERT INTO users
               (name, email, password, role, is_admin, is_super_admin, added_by,
                analysis_scope_limited, max_tokens, created_at, updated_at)
             VALUES ($1, $2, $3, $4, $5, false, $6, true, 32768, now(), now())",
        )
        .bind(&name)
        .bind(&email)
        .bind(&hashed)
        .bind(role_id.map(|id| id as i32))
        .bind(is_admin)
        .bind(current.id)
        .execute(&state.db)
        .await?;
        imported += 1;
    }

    if !errors.is_empty() {
        return Err(AppError::BadRequest(errors.join("\n")));
    }

    Ok(Json(json!({
        "success": true,
        "imported": imported,
        "message": "Pengguna berhasil diimpor."
    })))
}
