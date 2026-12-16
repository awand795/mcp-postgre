use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    auth::{hash_api_token, new_api_token, CurrentUser},
    error::AppError,
    state::AppState,
};

/// Baris daftar pengguna: id, nama, keterangan, email, id peran, nama peran, admin,
/// super admin, id penambah, nama penambah, batas token, cakupan dibatasi, terakhir
/// terlihat, waktu dibuat, dan apakah punya token MCP.
type UserListRow = (
    i64,
    String,
    Option<String>,
    String,
    Option<i32>,
    Option<String>,
    bool,
    bool,
    Option<i64>,
    Option<String>,
    i32,
    bool,
    Option<chrono::NaiveDateTime>,
    Option<chrono::NaiveDateTime>,
    bool,
);

/// Baris daftar koneksi basis data tanpa kolom rahasia.
#[derive(Debug, sqlx::FromRow)]
struct DatabaseListRow {
    id: i64,
    name: String,
    code: Option<String>,
    driver: String,
    host: Option<String>,
    database: Option<String>,
    is_active: bool,
    is_default: bool,
    last_tested_at: Option<chrono::NaiveDateTime>,
    test_status: Option<String>,
    schema: Option<String>,
    username: Option<String>,
    table_filters: Option<String>,
    ssl_mode: Option<String>,
    description: Option<String>,
    connection_timeout: Option<i32>,
    ssh_host: Option<String>,
    ssh_port: Option<i32>,
    ssh_username: Option<String>,
    ssh_auth_type: Option<String>,
    use_ssh: bool,
    has_password: bool,
    has_ssh_password: bool,
    has_ssh_key: bool,
}

#[derive(Debug, Serialize)]
pub struct Stats {
    pub users: i64,
    pub sessions: i64,
    pub messages: i64,
    pub databases: i64,
    pub ai_models: i64,
}

pub async fn stats(
    axum::extract::State(state): axum::extract::State<AppState>,
    user: CurrentUser,
) -> Result<axum::Json<Stats>, AppError> {
    user.require_admin()?;

    // Satu query: menghindari lima round-trip dan lima pengambilan koneksi pool.
    // Tabel opsional dihitung lewat subquery agar skema parsial tetap terlayani.
    let (users, sessions, messages, databases, ai_models): (i64, i64, i64, i64, i64) =
        sqlx::query_as(
            "SELECT
                (SELECT count(*) FROM users) AS users,
                (SELECT count(*) FROM chat_sessions) AS sessions,
                (SELECT count(*) FROM chat_messages) AS messages,
                (SELECT count(*) FROM database_connections) AS databases,
                (SELECT count(*) FROM ai_models) AS ai_models",
        )
        .fetch_one(&state.db)
        .await?;

    Ok(axum::Json(Stats {
        users,
        sessions,
        messages,
        databases,
        ai_models,
    }))
}

#[derive(Debug, Serialize)]
pub struct UserRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
    pub email: String,
    pub role_id: Option<i32>,
    pub role: Option<String>,
    pub is_admin: bool,
    pub is_super_admin: bool,
    pub added_by: Option<i64>,
    pub added_by_name: Option<String>,
    pub max_tokens: i32,
    pub analysis_scope_limited: bool,
    pub is_online: bool,
    pub last_seen_at: Option<chrono::NaiveDateTime>,
    pub created_at: Option<chrono::NaiveDateTime>,
    /// Model AI yang dipilih untuk pengguna ini.
    pub ai_model_ids: Vec<i64>,
    /// Kunci API yang dipakai pengguna ini.
    pub ai_key_ids: Vec<i64>,
    /// Admin yang mengelola pengguna ini.
    pub manager_ids: Vec<i64>,
    pub has_mcp_token: bool,
}

/// Jawaban halaman pengguna: daftar pada halaman ini beserta pilihan yang
/// dibutuhkan formulir, sama seperti data yang dikirim halaman aplikasi lama.
#[derive(Debug, Serialize)]
pub struct UserPage {
    pub items: Vec<UserRow>,
    pub total: i64,
    pub page: i64,
    pub per_page: i64,
    pub roles: Vec<RoleRow>,
    pub models: Vec<ModelRow>,
    pub keys: Vec<KeyRow>,
    pub admins: Vec<(i64, String)>,
    pub stats: UserStats,
}

/// Jumlah pengguna terlihat, yang sedang online, dan yang tidak.
#[derive(Debug, Serialize)]
pub struct UserStats {
    pub total: i64,
    pub online: i64,
    pub offline: i64,
}

#[derive(Debug, Deserialize)]
pub struct UserListQuery {
    pub search: Option<String>,
    pub role_filter: Option<i32>,
    /// `online` atau `offline`.
    pub status_filter: Option<String>,
    pub page: Option<i64>,
    pub per_page: Option<i64>,
}

pub async fn list_users(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Query(query): axum::extract::Query<UserListQuery>,
) -> Result<axum::Json<UserPage>, AppError> {
    current.require_admin()?;

    let per_page = query.per_page.unwrap_or(10).clamp(1, 200);
    let page = query.page.unwrap_or(1).max(1);
    let offset = (page - 1) * per_page;
    let search = query
        .search
        .as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(|text| format!("%{text}%"));
    let status = query
        .status_filter
        .as_deref()
        .map(str::trim)
        .filter(|text| matches!(*text, "online" | "offline"));

    // Admin biasa hanya melihat akun yang ia tambahkan atau yang ia kelola.
    // Super admin melihat seluruh daftar.
    const VISIBLE: &str = "($1::bool OR u.added_by = $2
                OR EXISTS (SELECT 1 FROM user_managers m
                           WHERE m.user_id = u.id AND m.admin_id = $2))";

    // Saringan yang sama dipakai untuk menghitung jumlah baris dan mengambil halaman,
    // supaya nomor halaman cocok dengan hasil yang tampil.
    const MATCH: &str = "($3::text IS NULL OR u.name ILIKE $3 OR u.email ILIKE $3)
           AND ($4::int IS NULL OR u.role = $4)
           AND ($5::text IS NULL
                OR ($5 = 'online' AND u.last_seen_at > now() - interval '300 seconds')
                OR ($5 = 'offline'
                    AND (u.last_seen_at IS NULL
                         OR u.last_seen_at <= now() - interval '300 seconds')))";

    let total: (i64,) = sqlx::query_as(&format!(
        "SELECT count(*) FROM users u WHERE {VISIBLE} AND {MATCH}"
    ))
    .bind(current.is_super_admin)
    .bind(current.id)
    .bind(&search)
    .bind(query.role_filter)
    .bind(status)
    .fetch_one(&state.db)
    .await?;

    // Ringkasan jumlah tidak ikut tersaring agar tetap menggambarkan keseluruhan.
    let overall: (i64,) = sqlx::query_as(&format!(
        "SELECT count(*) FROM users u WHERE {VISIBLE}"
    ))
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_one(&state.db)
    .await?;

    let online: (i64,) = sqlx::query_as(&format!(
        "SELECT count(*) FROM users u
         WHERE {VISIBLE} AND u.last_seen_at > now() - interval '300 seconds'"
    ))
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_one(&state.db)
    .await?;

    let rows: Vec<UserListRow> = sqlx::query_as(&format!(
        "SELECT u.id, u.name, u.description, u.email, u.role, r.name, u.is_admin,
                u.is_super_admin, u.added_by, a.name, u.max_tokens,
                u.analysis_scope_limited, u.last_seen_at, u.created_at,
                (u.mcp_api_token IS NOT NULL)
         FROM users u
         LEFT JOIN roles r ON r.id = u.role
         LEFT JOIN users a ON a.id = u.added_by
         WHERE {VISIBLE} AND {MATCH}
         ORDER BY u.id DESC
         LIMIT $6 OFFSET $7"
    ))
    .bind(current.is_super_admin)
    .bind(current.id)
    .bind(search)
    .bind(query.role_filter)
    .bind(status)
    .bind(per_page)
    .bind(offset)
    .fetch_all(&state.db)
    .await?;

    // Data pilihan diambil sekaligus agar tidak ada permintaan berulang per baris.
    let rows = decorate_users(&state, rows, current.is_super_admin, current.id).await?;

    let roles: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, name, description FROM roles ORDER BY name")
            .fetch_all(&state.db)
            .await?;

    let models = load_models(&state).await?;
    let keys = load_keys(&state, current.is_super_admin, current.id).await?;

    let admins: Vec<(i64, String)> = sqlx::query_as(
        "SELECT id, name FROM users WHERE is_admin = true OR is_super_admin = true ORDER BY name",
    )
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(UserPage {
        items: rows,
        total: total.0,
        page,
        per_page,
        roles: roles
            .into_iter()
            .map(|(id, name, description)| RoleRow {
                id,
                name,
                description,
            })
            .collect(),
        models,
        keys,
        admins,
        stats: UserStats {
            total: overall.0,
            online: online.0.min(overall.0),
            offline: overall.0 - online.0.min(overall.0),
        },
    }))
}

/// Melengkapi baris pengguna dengan daftar model, kunci API, dan pengelola.
async fn decorate_users(
    state: &AppState,
    rows: Vec<UserListRow>,
    is_super_admin: bool,
    current_id: i64,
) -> Result<Vec<UserRow>, AppError> {
    if rows.is_empty() {
        return Ok(Vec::new());
    }

    let ids: Vec<i64> = rows.iter().map(|row| row.0).collect();

    let model_pairs: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT user_id, model_id FROM user_ai_models WHERE is_enabled = true AND user_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&state.db)
    .await?;

    let key_pairs: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT user_id, api_key_id FROM user_ai_keys WHERE is_enabled = true AND user_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&state.db)
    .await?;

    let manager_pairs: Vec<(i64, i64)> = sqlx::query_as(
        "SELECT user_id, admin_id FROM user_managers WHERE user_id = ANY($1)",
    )
    .bind(&ids)
    .fetch_all(&state.db)
    .await?;

    let _ = (is_super_admin, current_id);
    let now = chrono::Utc::now().naive_utc();

    Ok(rows
        .into_iter()
        .map(
            |(
                id,
                name,
                description,
                email,
                role_id,
                role,
                is_admin,
                is_super_admin,
                added_by,
                added_by_name,
                max_tokens,
                analysis_scope_limited,
                last_seen_at,
                created_at,
                has_mcp_token,
            )| {
                let pick = |pairs: &Vec<(i64, i64)>| -> Vec<i64> {
                    pairs
                        .iter()
                        .filter(|(user, _)| *user == id)
                        .map(|(_, other)| *other)
                        .collect()
                };

                // Sama seperti `User::isOnline()`: aktif dalam lima menit terakhir.
                let is_online = last_seen_at.is_some_and(|seen| {
                    now.signed_duration_since(seen) <= chrono::Duration::seconds(300)
                });

                UserRow {
                    id,
                    name,
                    description,
                    email,
                    role_id,
                    role,
                    is_admin,
                    is_super_admin,
                    added_by,
                    added_by_name,
                    max_tokens,
                    analysis_scope_limited,
                    is_online,
                    last_seen_at,
                    created_at,
                    ai_model_ids: pick(&model_pairs),
                    ai_key_ids: pick(&key_pairs),
                    manager_ids: pick(&manager_pairs),
                    has_mcp_token,
                }
            },
        )
        .collect())
}

/// Daftar model AI aktif beserta nama penyedianya.
async fn load_models(state: &AppState) -> Result<Vec<ModelRow>, AppError> {
    let rows: Vec<(i64, String, String, String, bool)> = sqlx::query_as(
        "SELECT m.id, m.model_name, m.display_name, p.name, m.is_active
         FROM ai_models m JOIN ai_providers p ON p.id = m.provider_id
         WHERE m.is_active = true
         ORDER BY p.name, m.display_name",
    )
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(
            |(id, model_name, display_name, provider, is_active)| ModelRow {
                id,
                model_name,
                display_name,
                provider,
                is_active,
            },
        )
        .collect())
}

/// Daftar kunci API aktif. Admin biasa hanya melihat kunci yang ia tambahkan.
async fn load_keys(
    state: &AppState,
    is_super_admin: bool,
    current_id: i64,
) -> Result<Vec<KeyRow>, AppError> {
    let rows: Vec<(i64, String, i64, String, bool, i64)> = sqlx::query_as(
        "SELECT k.id, k.key_name, k.provider_id, p.name, k.limit_reached, k.usage_count
         FROM ai_api_keys k JOIN ai_providers p ON p.id = k.provider_id
         WHERE k.is_active = true AND ($1::bool OR k.added_by = $2)
         ORDER BY p.name, k.key_name",
    )
    .bind(is_super_admin)
    .bind(current_id)
    .fetch_all(&state.db)
    .await?;

    Ok(rows
        .into_iter()
        .map(
            |(id, key_name, provider_id, provider, limit_reached, usage_count)| KeyRow {
                id,
                key_name,
                provider_id,
                provider,
                limit_reached,
                usage_count,
            },
        )
        .collect())
}

#[derive(Debug, Deserialize)]
pub struct CreateUserPayload {
    pub name: String,
    pub description: Option<String>,
    pub email: String,
    pub password: String,
    /// Id peran. Aplikasi lama mewajibkan peran dipilih.
    pub role: Option<i32>,
    pub is_admin: Option<bool>,
    pub is_super_admin: Option<bool>,
    pub added_by: Option<i64>,
    pub max_tokens: Option<i32>,
    pub analysis_scope_limited: Option<bool>,
    pub ai_models: Option<Vec<i64>>,
    pub ai_keys: Option<Vec<i64>>,
    pub managers: Option<Vec<i64>>,
}

/// Memeriksa setelan AI: setiap model yang dipilih harus punya kunci API dari
/// penyedia yang sama, dan admin biasa hanya boleh memberi kunci miliknya sendiri.
async fn validate_ai_config(
    state: &AppState,
    current: &CurrentUser,
    model_ids: &[i64],
    key_ids: &[i64],
) -> Result<(), AppError> {
    if !current.is_super_admin && !key_ids.is_empty() {
        let owned: (i64,) =
            sqlx::query_as("SELECT count(*) FROM ai_api_keys WHERE id = ANY($1) AND added_by = $2")
                .bind(key_ids)
                .bind(current.id)
                .fetch_one(&state.db)
                .await?;
        if owned.0 < key_ids.len() as i64 {
            return Err(AppError::BadRequest(
                "Anda hanya dapat memberikan akses kunci API yang Anda tambahkan sendiri.".into(),
            ));
        }
    }

    if model_ids.is_empty() {
        return Ok(());
    }

    let models: Vec<(i64, String, i64, String)> = sqlx::query_as(
        "SELECT m.id, m.display_name, m.provider_id, p.name
         FROM ai_models m JOIN ai_providers p ON p.id = m.provider_id
         WHERE m.id = ANY($1)",
    )
    .bind(model_ids)
    .fetch_all(&state.db)
    .await?;

    let key_providers: Vec<(i64,)> =
        sqlx::query_as("SELECT DISTINCT provider_id FROM ai_api_keys WHERE id = ANY($1)")
            .bind(key_ids)
            .fetch_all(&state.db)
            .await?;
    let provider_ids: Vec<i64> = key_providers.into_iter().map(|(id,)| id).collect();

    for (_, display_name, provider_id, provider_name) in models {
        if !provider_ids.contains(&provider_id) {
            return Err(AppError::BadRequest(format!(
                "Anda memilih model {display_name} ({provider_name}), tetapi belum memilih kunci API untuk penyedia tersebut."
            )));
        }
    }

    Ok(())
}

/// Menyimpan pilihan model dan kunci API pengguna. Daftar kosong menghapus semua.
async fn sync_ai_config(
    state: &AppState,
    user_id: i64,
    model_ids: &[i64],
    key_ids: &[i64],
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM user_ai_models WHERE user_id = $1")
        .bind(user_id)
        .execute(&state.db)
        .await?;
    for model_id in model_ids {
        sqlx::query(
            "INSERT INTO user_ai_models (user_id, model_id, is_enabled)
             VALUES ($1, $2, true) ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(model_id)
        .execute(&state.db)
        .await?;
    }

    sqlx::query("DELETE FROM user_ai_keys WHERE user_id = $1")
        .bind(user_id)
        .execute(&state.db)
        .await?;
    for key_id in key_ids {
        sqlx::query(
            "INSERT INTO user_ai_keys (user_id, api_key_id, is_enabled)
             VALUES ($1, $2, true) ON CONFLICT DO NOTHING",
        )
        .bind(user_id)
        .bind(key_id)
        .execute(&state.db)
        .await?;
    }

    Ok(())
}

/// Menyimpan admin yang mengelola pengguna. Administrator tidak perlu pengelola.
async fn sync_managers(
    state: &AppState,
    user_id: i64,
    manager_ids: &[i64],
) -> Result<(), AppError> {
    sqlx::query("DELETE FROM user_managers WHERE user_id = $1")
        .bind(user_id)
        .execute(&state.db)
        .await?;
    for admin_id in manager_ids {
        sqlx::query("INSERT INTO user_managers (user_id, admin_id) VALUES ($1, $2) ON CONFLICT DO NOTHING")
            .bind(user_id)
            .bind(admin_id)
            .execute(&state.db)
            .await?;
    }
    Ok(())
}

pub async fn create_user(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::Json(payload): axum::Json<CreateUserPayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;

    let name = payload.name.trim();
    let email = payload.email.trim().to_lowercase();

    if name.is_empty() {
        return Err(AppError::BadRequest("Nama wajib diisi.".into()));
    }
    if !email.contains('@') || email.len() < 5 {
        return Err(AppError::BadRequest("Format email tidak valid.".into()));
    }
    // Aplikasi lama memakai batas minimal enam karakter.
    if payload.password.chars().count() < 6 {
        return Err(AppError::BadRequest("Kata sandi minimal 6 karakter.".into()));
    }
    if payload.role.is_none() {
        return Err(AppError::BadRequest("Peran wajib dipilih.".into()));
    }

    let wants_admin = payload.is_admin.unwrap_or(false);
    let wants_super = payload.is_super_admin.unwrap_or(false);
    if wants_admin && wants_super {
        return Err(AppError::BadRequest(
            "Tidak bisa memilih Admin dan Admin utama sekaligus.".into(),
        ));
    }

    // Hanya admin utama yang boleh melahirkan administrator baru.
    let (is_admin, is_super_admin) = if current.is_super_admin {
        (wants_admin, wants_super)
    } else {
        (false, false)
    };

    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE lower(email) = $1")
        .bind(&email)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::Conflict("Email sudah terdaftar.".into()));
    }

    let model_ids = payload.ai_models.unwrap_or_default();
    let key_ids = payload.ai_keys.unwrap_or_default();
    validate_ai_config(&state, &current, &model_ids, &key_ids).await?;

    let hash = crate::auth::hash_password(&payload.password)?;

    // Admin utama boleh menunjuk penambah lain; selain itu penambah adalah diri sendiri.
    let added_by = if current.is_super_admin {
        payload.added_by.or(Some(current.id))
    } else {
        Some(current.id)
    };

    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO users (name, description, email, password, role, is_admin, is_super_admin,
                            added_by, max_tokens, analysis_scope_limited)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10) RETURNING id",
    )
    .bind(name)
    .bind(payload.description.as_deref().map(str::trim))
    .bind(&email)
    .bind(hash)
    .bind(payload.role)
    .bind(is_admin)
    .bind(is_super_admin)
    .bind(added_by)
    .bind(payload.max_tokens.unwrap_or(32768).clamp(256, 2_000_000))
    .bind(payload.analysis_scope_limited.unwrap_or(true))
    .fetch_one(&state.db)
    .await?;

    sync_ai_config(&state, id, &model_ids, &key_ids).await?;

    // Administrator tidak punya pengelola. Admin biasa otomatis mengelola akun
    // yang ia buat sendiri, sedangkan admin utama boleh memilih sendiri.
    let managers = if is_admin || is_super_admin {
        Vec::new()
    } else if current.is_super_admin {
        payload.managers.unwrap_or_default()
    } else {
        vec![current.id]
    };
    sync_managers(&state, id, &managers).await?;

    Ok(axum::Json(
        json!({ "id": id, "message": "Pengguna berhasil ditambahkan." }),
    ))
}

/// Memastikan pengguna boleh diubah oleh admin yang sedang masuk, sama seperti
/// `checkUserAuthorization` pada aplikasi lama.
pub async fn ensure_user_owner(
    state: &AppState,
    current: &CurrentUser,
    user_id: i64,
) -> Result<(), AppError> {
    if current.is_super_admin {
        return Ok(());
    }

    let row: Option<(Option<i64>, bool)> =
        sqlx::query_as("SELECT added_by, is_super_admin FROM users WHERE id = $1")
            .bind(user_id)
            .fetch_optional(&state.db)
            .await?;

    let (added_by, is_super_admin) =
        row.ok_or_else(|| AppError::NotFound("Pengguna tidak ditemukan.".into()))?;

    if is_super_admin {
        return Err(AppError::Forbidden(
            "Akun admin utama hanya bisa diubah oleh admin utama lain.".into(),
        ));
    }

    if added_by == Some(current.id) {
        return Ok(());
    }

    let managed: (i64,) =
        sqlx::query_as("SELECT count(*) FROM user_managers WHERE user_id = $1 AND admin_id = $2")
            .bind(user_id)
            .bind(current.id)
            .fetch_one(&state.db)
            .await?;

    if managed.0 > 0 {
        Ok(())
    } else {
        Err(AppError::Forbidden("Anda tidak berwenang atas akun ini.".into()))
    }
}

#[derive(Debug, Deserialize)]
pub struct UpdateUserPayload {
    pub name: Option<String>,
    pub description: Option<String>,
    pub email: Option<String>,
    pub role: Option<i32>,
    pub is_admin: Option<bool>,
    pub is_super_admin: Option<bool>,
    pub added_by: Option<i64>,
    pub max_tokens: Option<i32>,
    pub analysis_scope_limited: Option<bool>,
    pub password: Option<String>,
    pub ai_models: Option<Vec<i64>>,
    pub ai_keys: Option<Vec<i64>>,
    pub managers: Option<Vec<i64>>,
}

pub async fn update_user(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<UpdateUserPayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_user_owner(&state, &current, id).await?;

    let name = payload.name.as_deref().map(str::trim).unwrap_or("");
    if name.is_empty() {
        return Err(AppError::BadRequest("Nama wajib diisi.".into()));
    }
    if payload.role.is_none() {
        return Err(AppError::BadRequest("Peran wajib dipilih.".into()));
    }
    if payload.is_admin.unwrap_or(false) && payload.is_super_admin.unwrap_or(false) {
        return Err(AppError::BadRequest(
            "Tidak bisa memilih Admin dan Admin utama sekaligus.".into(),
        ));
    }

    let email = payload.email.as_deref().map(|text| text.trim().to_lowercase());
    if let Some(email) = email.as_deref() {
        if !email.contains('@') || email.len() < 5 {
            return Err(AppError::BadRequest("Format email tidak valid.".into()));
        }
        let taken: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM users WHERE lower(email) = $1 AND id <> $2")
                .bind(email)
                .bind(id)
                .fetch_optional(&state.db)
                .await?;
        if taken.is_some() {
            return Err(AppError::Conflict("Email sudah dipakai akun lain.".into()));
        }
    }

    let model_ids = payload.ai_models.clone().unwrap_or_default();
    let key_ids = payload.ai_keys.clone().unwrap_or_default();
    if payload.ai_models.is_some() || payload.ai_keys.is_some() {
        validate_ai_config(&state, &current, &model_ids, &key_ids).await?;
    }

    // Status administrator hanya bisa diubah admin utama. Bagi admin biasa, nilai
    // lama dipertahankan, sama seperti aplikasi lama.
    let (is_admin, is_super_admin) = if current.is_super_admin {
        (
            payload.is_admin.unwrap_or(false),
            payload.is_super_admin.unwrap_or(false),
        )
    } else {
        let row: (bool, bool) =
            sqlx::query_as("SELECT is_admin, is_super_admin FROM users WHERE id = $1")
                .bind(id)
                .fetch_one(&state.db)
                .await?;
        row
    };

    sqlx::query(
        "UPDATE users SET name = $1, description = $2, email = COALESCE($3, email),
                role = $4, is_admin = $5, is_super_admin = $6,
                max_tokens = $7, analysis_scope_limited = $8, updated_at = now()
         WHERE id = $9",
    )
    .bind(name)
    .bind(payload.description.as_deref().map(str::trim))
    .bind(email.as_deref())
    .bind(payload.role)
    .bind(is_admin)
    .bind(is_super_admin)
    .bind(payload.max_tokens.unwrap_or(32768).clamp(256, 2_000_000))
    .bind(payload.analysis_scope_limited.unwrap_or(true))
    .bind(id)
    .execute(&state.db)
    .await?;

    if current.is_super_admin {
        sqlx::query("UPDATE users SET added_by = $1 WHERE id = $2")
            .bind(payload.added_by)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    if let Some(password) = payload.password.as_deref() {
        if password.chars().count() < 6 {
            return Err(AppError::BadRequest("Kata sandi minimal 6 karakter.".into()));
        }
        let hash = crate::auth::hash_password(password)?;
        sqlx::query("UPDATE users SET password = $1 WHERE id = $2")
            .bind(hash)
            .bind(id)
            .execute(&state.db)
            .await?;
    }

    if payload.ai_models.is_some() || payload.ai_keys.is_some() {
        sync_ai_config(&state, id, &model_ids, &key_ids).await?;
    }

    if is_admin || is_super_admin {
        sync_managers(&state, id, &[]).await?;
    } else if current.is_super_admin {
        sync_managers(&state, id, &payload.managers.clone().unwrap_or_default()).await?;
    }

    Ok(axum::Json(
        json!({ "success": true, "message": "Pengguna berhasil diperbarui." }),
    ))
}

pub async fn delete_user(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_user_owner(&state, &current, id).await?;

    if id == current.id {
        return Err(AppError::BadRequest(
            "Anda tidak bisa menghapus akun sendiri.".into(),
        ));
    }

    let target: (bool,) = sqlx::query_as("SELECT is_super_admin FROM users WHERE id = $1")
        .bind(id)
        .fetch_one(&state.db)
        .await?;

    if target.0 {
        return Err(AppError::Forbidden(
            "Akun admin utama tidak bisa dihapus.".into(),
        ));
    }

    // Relasi ikut terhapus lewat kunci asing bertingkat pada skema.
    sqlx::query("DELETE FROM users WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(
        json!({ "success": true, "message": "Pengguna berhasil dihapus." }),
    ))
}

/// Menyalakan atau mematikan satu model AI untuk pengguna.
pub async fn toggle_user_model(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path((id, model_id)): axum::extract::Path<(i64, i64)>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_user_owner(&state, &current, id).await?;

    // Sama seperti aplikasi lama: hanya membalik baris yang sudah ada.
    sqlx::query(
        "UPDATE user_ai_models SET is_enabled = NOT is_enabled, updated_at = now()
         WHERE user_id = $1 AND model_id = $2",
    )
    .bind(id)
    .bind(model_id)
    .execute(&state.db)
    .await?;

    Ok(axum::Json(json!({ "success": true })))
}

/// Menyalakan atau mematikan satu kunci API untuk pengguna.
pub async fn toggle_user_key(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path((id, key_id)): axum::extract::Path<(i64, i64)>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_user_owner(&state, &current, id).await?;

    sqlx::query(
        "UPDATE user_ai_keys SET is_enabled = NOT is_enabled, updated_at = now()
         WHERE user_id = $1 AND api_key_id = $2",
    )
    .bind(id)
    .bind(key_id)
    .execute(&state.db)
    .await?;

    Ok(axum::Json(json!({ "success": true })))
}

/// Menyimpan pilihan model dan kunci API pengguna dari formulir.
pub async fn update_user_ai_config(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<AiConfigPayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_user_owner(&state, &current, id).await?;

    validate_ai_config(&state, &current, &payload.ai_models, &payload.ai_keys).await?;
    sync_ai_config(&state, id, &payload.ai_models, &payload.ai_keys).await?;

    Ok(axum::Json(json!({ "success": true })))
}

#[derive(Debug, Deserialize)]
pub struct AiConfigPayload {
    #[serde(default)]
    pub ai_models: Vec<i64>,
    #[serde(default)]
    pub ai_keys: Vec<i64>,
}

#[derive(Debug, Serialize)]
pub struct RoleRow {
    pub id: i64,
    pub name: String,
    pub description: Option<String>,
}

pub async fn list_roles(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<RoleRow>>, AppError> {
    current.require_admin()?;

    let rows: Vec<(i64, String, Option<String>)> = sqlx::query_as(
        "SELECT id, name, description FROM roles
         WHERE $1::bool OR added_by = $2
         ORDER BY name",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(|(id, name, description)| RoleRow {
                id,
                name,
                description,
            })
            .collect(),
    ))
}

/// Memastikan peran boleh diubah oleh admin yang sedang masuk.
async fn ensure_role_owner(
    state: &AppState,
    current: &CurrentUser,
    role_id: i64,
) -> Result<(), AppError> {
    let row: Option<(Option<i64>,)> = sqlx::query_as("SELECT added_by FROM roles WHERE id = $1")
        .bind(role_id)
        .fetch_optional(&state.db)
        .await?;

    let (added_by,) = row.ok_or_else(|| AppError::NotFound("Peran tidak ditemukan.".into()))?;
    if current.is_super_admin || added_by == Some(current.id) {
        Ok(())
    } else {
        Err(AppError::Forbidden("Anda tidak berwenang atas peran ini.".into()))
    }
}

/// Isian peran baru atau perubahan peran.
#[derive(Debug, Deserialize)]
pub struct RolePayload {
    pub name: String,
    pub description: Option<String>,
}

fn validate_role_name(name: &str) -> Result<String, AppError> {
    let name = name.trim();
    if name.is_empty() {
        return Err(AppError::BadRequest("Nama peran wajib diisi.".into()));
    }
    Ok(name.to_string())
}

pub async fn create_role(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::Json(payload): axum::Json<RolePayload>,
) -> Result<axum::Json<RoleRow>, AppError> {
    current.require_admin()?;

    let name = validate_role_name(&payload.name)?;
    let exists: Option<(i64,)> = sqlx::query_as("SELECT id FROM roles WHERE name = $1")
        .bind(&name)
        .fetch_optional(&state.db)
        .await?;
    if exists.is_some() {
        return Err(AppError::Conflict("Nama peran sudah dipakai.".into()));
    }

    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());

    let (id,): (i64,) = sqlx::query_as(
        "INSERT INTO roles (name, description, added_by, created_at, updated_at)
         VALUES ($1, $2, $3, now(), now()) RETURNING id",
    )
    .bind(&name)
    .bind(description)
    .bind(current.id)
    .fetch_one(&state.db)
    .await?;

    Ok(axum::Json(RoleRow {
        id,
        name,
        description: description.map(str::to_string),
    }))
}

pub async fn update_role(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<RolePayload>,
) -> Result<axum::Json<RoleRow>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    let name = validate_role_name(&payload.name)?;
    let other: Option<(i64,)> = sqlx::query_as("SELECT id FROM roles WHERE name = $1 AND id <> $2")
        .bind(&name)
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if other.is_some() {
        return Err(AppError::Conflict("Nama peran sudah dipakai.".into()));
    }

    let description = payload
        .description
        .as_deref()
        .map(str::trim)
        .filter(|d| !d.is_empty());

    sqlx::query(
        "UPDATE roles SET name = $1, description = $2, updated_at = now() WHERE id = $3",
    )
    .bind(&name)
    .bind(description)
    .bind(id)
    .execute(&state.db)
    .await?;

    Ok(axum::Json(RoleRow {
        id,
        name,
        description: description.map(str::to_string),
    }))
}

pub async fn delete_role(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    // Peran yang masih dipakai pengguna tidak boleh dihapus agar mereka tidak
    // kehilangan akses tanpa disadari.
    let in_use: Option<(i64,)> = sqlx::query_as("SELECT id FROM users WHERE role = $1 LIMIT 1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    if in_use.is_some() {
        return Err(AppError::BadRequest(
            "Peran masih dipakai pengguna. Pindahkan pengguna itu ke peran lain dulu.".into(),
        ));
    }

    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;
    sqlx::query("DELETE FROM roles WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(json!({ "success": true })))
}

/// Satu izin tabel pada sebuah peran.
#[derive(Debug, Serialize)]
pub struct RolePermissionRow {
    pub id: i64,
    pub database_code: Option<String>,
    pub schema_name: Option<String>,
    pub table_name: String,
}

pub async fn list_role_permissions(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<Vec<RolePermissionRow>>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    let rows: Vec<(i64, Option<String>, Option<String>, String)> = sqlx::query_as(
        "SELECT id, database_code, schema_name, table_name
         FROM role_permissions
         WHERE role_id = $1
         ORDER BY database_code, schema_name, table_name",
    )
    .bind(id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(
                |(id, database_code, schema_name, table_name)| RolePermissionRow {
                    id,
                    database_code,
                    schema_name,
                    table_name,
                },
            )
            .collect(),
    ))
}

#[derive(Debug, Deserialize)]
pub struct PermissionsPayload {
    /// Setiap izin ditulis `database_code|schema_name|table_name`, sama seperti
    /// yang dipilih pada halaman peran aplikasi lama.
    #[serde(default)]
    pub tables: Vec<String>,
}

/// Mengganti seluruh izin sebuah peran.
pub async fn update_role_permissions(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
    axum::Json(payload): axum::Json<PermissionsPayload>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    current.require_admin()?;
    ensure_role_owner(&state, &current, id).await?;

    // Sumber data yang aktif dan boleh dipakai admin ini.
    let sources: Vec<(String, Option<String>, String)> = sqlx::query_as(
        "SELECT COALESCE(NULLIF(\"database\", ''), code, ''), schema, driver
         FROM database_connections
         WHERE is_active = true AND ($1::bool OR added_by = $2)
         ORDER BY is_default DESC, id",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    let mut tx = state.db.begin().await?;
    sqlx::query("DELETE FROM role_permissions WHERE role_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;

    for entry in payload.tables {
        let entry = entry.trim();
        if entry.is_empty() {
            continue;
        }
        let parts: Vec<&str> = entry.split('|').map(str::trim).collect();

        let (database_code, schema_name, table_name) = if parts.len() == 3 {
            // Pastikan tabel berasal dari sumber data yang aktif dan boleh dipakai.
            if !sources.iter().any(|(code, _, _)| code == parts[0]) {
                continue;
            }
            (
                parts[0].to_string(),
                Some(parts[1].to_string()),
                parts[2].to_string(),
            )
        } else {
            // Bentuk lama tanpa sumber dan skema: pakai sumber aktif pertama.
            let Some((code, schema, driver)) = sources.first() else {
                continue;
            };
            let schema = schema.clone().unwrap_or_else(|| {
                crate::driver::Driver::parse(driver)
                    .and_then(|d| d.default_schema().map(str::to_string))
                    .unwrap_or_else(|| "public".to_string())
            });
            (code.clone(), Some(schema), parts[0].to_string())
        };

        if table_name.is_empty() {
            continue;
        }

        sqlx::query(
            "INSERT INTO role_permissions (role_id, database_code, schema_name, table_name, created_at, updated_at)
             VALUES ($1, $2, $3, $4, now(), now())",
        )
        .bind(id)
        .bind(&database_code)
        .bind(&schema_name)
        .bind(&table_name)
        .execute(&mut *tx)
        .await?;
    }

    tx.commit().await?;

    Ok(axum::Json(json!({ "success": true })))
}

/// Satu tabel yang bisa dipilih pada pengaturan izin peran.
#[derive(Debug, Serialize)]
pub struct AvailableTable {
    pub database_code: String,
    pub database_name: String,
    pub schema_name: String,
    pub table_name: String,
    pub table_type: String,
}

/// Daftar seluruh tabel dari sumber data aktif yang boleh dipakai admin ini.
pub async fn list_available_tables(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<AvailableTable>>, AppError> {
    current.require_admin()?;

    let rows: Vec<(i64, String, String)> = sqlx::query_as(
        "SELECT id, name, COALESCE(NULLIF(\"database\", ''), code, '')
         FROM database_connections
         WHERE is_active = true AND ($1::bool OR added_by = $2)
         ORDER BY is_default DESC, id",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    let mut tables: Vec<AvailableTable> = Vec::new();
    for (id, name, code) in rows {
        // Satu sumber data yang gagal dihubungi tidak boleh menggagalkan daftar.
        let source = match crate::datasource::source_by_id(&state, id).await {
            Ok(source) => source,
            Err(err) => {
                tracing::warn!(source = %name, error = ?err, "daftar tabel dilewati");
                continue;
            }
        };
        let found = match crate::driver::tables(&source.backend).await {
            Ok(found) => found,
            Err(err) => {
                tracing::warn!(source = %name, error = ?err, "daftar tabel dilewati");
                continue;
            }
        };
        for (schema, table, table_type) in found {
            tables.push(AvailableTable {
                database_code: code.clone(),
                database_name: name.clone(),
                schema_name: schema,
                table_name: table,
                table_type,
            });
        }
        tracing::debug!(id, source = %name, "tabel tersedia dimuat");
    }

    // Kode sumber data mengikuti aplikasi lama, yaitu nama database. Bila dua
    // koneksi memakai nama database yang sama, izin berlaku untuk keduanya.
    tables.sort_by(|a, b| {
        a.database_code
            .cmp(&b.database_code)
            .then(a.schema_name.cmp(&b.schema_name))
            .then(a.table_name.cmp(&b.table_name))
    });
    tables.dedup_by(|a, b| {
        a.database_code == b.database_code
            && a.schema_name == b.schema_name
            && a.table_name == b.table_name
    });

    Ok(axum::Json(tables))
}

#[derive(Debug, Serialize)]
pub struct DatabaseRow {
    pub id: i64,
    pub name: String,
    pub code: String,
    pub driver: String,
    pub host: Option<String>,
    pub database: String,
    pub is_active: bool,
    pub is_default: bool,
    pub last_tested_at: Option<chrono::NaiveDateTime>,
    pub test_status: Option<String>,
    /// Nama driver yang mudah dibaca, kosong bila driver tidak dikenali.
    pub driver_label: Option<String>,
    /// Apakah driver ini bisa dipakai sistem sekarang.
    pub driver_supported: bool,
    pub schema: Option<String>,
    pub username: Option<String>,
    pub table_filters: Option<String>,
    pub ssl_mode: Option<String>,
    pub connection_timeout: Option<i32>,
    pub description: Option<String>,
    pub use_ssh: bool,
    pub ssh_host: Option<String>,
    pub ssh_port: Option<i32>,
    pub ssh_username: Option<String>,
    pub ssh_auth_type: Option<String>,
    pub has_password: bool,
    pub has_ssh_password: bool,
    pub has_ssh_key: bool,
}

/// Hasil uji koneksi, dipakai tombol "Uji koneksi" pada halaman admin.
#[derive(Debug, Serialize)]
pub struct TestConnectionResult {
    pub ok: bool,
    pub driver: String,
    pub version: Option<String>,
    pub table_count: Option<usize>,
    pub message: String,
}

impl DatabaseRow {
    fn driver_info(driver: &str) -> (Option<String>, bool) {
        match crate::driver::Driver::parse(driver) {
            Some(known) => (Some(known.label().to_string()), true),
            None => (None, false),
        }
    }
}

pub async fn list_databases(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<DatabaseRow>>, AppError> {
    current.require_admin()?;

    // Password, kunci SSH, dan opsi koneksi tidak pernah dikirim ke klien.
    let rows: Vec<DatabaseListRow> = sqlx::query_as(
        "SELECT id, name, code, driver, host, \"database\" AS database, is_active, is_default,
                last_tested_at, test_status, schema, username, table_filters, ssl_mode,
                description, connection_timeout, ssh_host,
                COALESCE(ssh_port, 22) AS ssh_port, ssh_username,
                COALESCE(ssh_auth_type, 'password') AS ssh_auth_type,
                COALESCE(use_ssh, false) AS use_ssh,
                (COALESCE(password, '') <> '') AS has_password,
                (COALESCE(ssh_password, '') <> '') AS has_ssh_password,
                (COALESCE(ssh_private_key, '') <> '') AS has_ssh_key
         FROM database_connections
         WHERE $1::bool OR added_by = $2
         ORDER BY is_default DESC, name ASC",
    )
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(|row| {
                let (driver_label, driver_supported) = DatabaseRow::driver_info(&row.driver);
                DatabaseRow {
                    id: row.id,
                    name: row.name,
                    code: row.code.unwrap_or_default(),
                    driver: row.driver,
                    host: row.host,
                    database: row.database.unwrap_or_default(),
                    is_active: row.is_active,
                    is_default: row.is_default,
                    last_tested_at: row.last_tested_at,
                    test_status: row.test_status,
                    driver_label,
                    driver_supported,
                    schema: row.schema,
                    username: row.username,
                    table_filters: row.table_filters,
                    ssl_mode: row.ssl_mode,
                    connection_timeout: row.connection_timeout,
                    description: row.description,
                    use_ssh: row.use_ssh,
                    ssh_host: row.ssh_host,
                    ssh_port: row.ssh_port,
                    ssh_username: row.ssh_username,
                    ssh_auth_type: row.ssh_auth_type,
                    has_password: row.has_password,
                    has_ssh_password: row.has_ssh_password,
                    has_ssh_key: row.has_ssh_key,
                }
            })
            .collect(),
    ))
}

/// Menguji satu sumber data dan menyimpan hasilnya.
///
/// Endpoint ini memakai jalur koneksi yang sama dengan analisis, jadi bila uji ini
/// berhasil, pertanyaan lewat chat juga akan berhasil.
pub async fn test_connection(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<TestConnectionResult>, AppError> {
    current.require_admin()?;

    let code: Option<(String, String)> = sqlx::query_as(
        "SELECT driver, COALESCE(NULLIF(\"database\", ''), code, '')
         FROM database_connections
         WHERE id = $1 AND ($2::bool OR added_by = $3)",
    )
    .bind(id)
    .bind(current.is_super_admin)
    .bind(current.id)
    .fetch_optional(&state.db)
    .await?;

    let (driver_name, code) = code.ok_or_else(|| {
        AppError::BadRequest("Sumber data tidak ditemukan atau bukan milik Anda.".into())
    })?;
    tracing::info!(%code, %driver_name, "menguji koneksi sumber data");

    let driver = crate::driver::Driver::parse(&driver_name);
    let outcome = match driver {
        Some(_) => crate::datasource::probe(&state, id).await,
        None => Err(AppError::BadRequest(format!(
            "Driver \"{driver_name}\" belum didukung."
        ))),
    };

    let (ok, message, version, table_count) = match outcome {
        Ok((version, table_count)) => (
            true,
            "Koneksi berhasil.".to_string(),
            Some(version),
            Some(table_count),
        ),
        Err(err) => {
            tracing::warn!(error = ?err, "uji koneksi gagal");
            (false, crate::error::friendly(&err), None, None)
        }
    };

    // Hasil uji disimpan agar daftar sumber data menampilkan status terakhir.
    let status = if ok { "success" } else { "failed" };
    sqlx::query(
        "UPDATE database_connections
         SET last_tested_at = NOW(), test_status = $2, updated_at = NOW()
         WHERE id = $1",
    )
    .bind(id)
    .bind(status)
    .execute(&state.db)
    .await?;

    Ok(axum::Json(TestConnectionResult {
        ok,
        driver: driver.map(|d| d.label().to_string()).unwrap_or(driver_name),
        version,
        table_count,
        message,
    }))
}

#[derive(Debug, Serialize)]
pub struct ModelRow {
    pub id: i64,
    pub model_name: String,
    pub display_name: String,
    pub provider: String,
    pub is_active: bool,
}

/// Kunci API milik satu penyedia. Nilai kuncinya sendiri tidak pernah dikirim.
#[derive(Debug, Serialize)]
pub struct KeyRow {
    pub id: i64,
    pub key_name: String,
    pub provider_id: i64,
    pub provider: String,
    pub limit_reached: bool,
    pub usage_count: i64,
}

pub async fn list_models(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
) -> Result<axum::Json<Vec<ModelRow>>, AppError> {
    // Model AI adalah konfigurasi global; semua admin boleh melihat, hanya super admin
    // yang nanti boleh mengubahnya.
    current.require_admin()?;

    // Seluruh model, termasuk yang nonaktif, agar halaman pengaturan bisa menampilkannya.
    let rows: Vec<(i64, String, String, String, bool)> = sqlx::query_as(
        "SELECT m.id, m.model_name, m.display_name, p.name, m.is_active
         FROM ai_models m JOIN ai_providers p ON p.id = m.provider_id
         ORDER BY p.name, m.display_name",
    )
    .fetch_all(&state.db)
    .await?;

    Ok(axum::Json(
        rows.into_iter()
            .map(
                |(id, model_name, display_name, provider, is_active)| ModelRow {
                    id,
                    model_name,
                    display_name,
                    provider,
                    is_active,
                },
            )
            .collect(),
    ))
}

/// Membuat ulang token MCP untuk pengguna. Nilai mentah hanya dikembalikan sekali;
/// yang tersimpan di database adalah hash SHA-256-nya.
///
/// Token dibuat 64 karakter heksadesimal, sama seperti `bin2hex(random_bytes(32))`
/// pada aplikasi lama.
pub async fn regenerate_mcp_token(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_user_owner(&state, &current, id).await?;

    // Tanpa flag `revoke`, token baru menggantikan yang lama secara atomik.
    let raw = new_api_token();
    sqlx::query("UPDATE users SET mcp_api_token = $1, updated_at = now() WHERE id = $2")
        .bind(hash_api_token(&raw))
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(serde_json::json!({
        "success": true,
        "message": "Token MCP berhasil dibuat. Salin sekarang — tidak akan ditampilkan lagi.",
        "mcp_api_token": raw,
        "user_id": id,
        "usage_example": format!("Authorization: Bearer {raw}"),
    })))
}

/// Mencabut token MCP pengguna.
pub async fn revoke_mcp_token(
    axum::extract::State(state): axum::extract::State<AppState>,
    current: CurrentUser,
    axum::extract::Path(id): axum::extract::Path<i64>,
) -> Result<axum::Json<serde_json::Value>, AppError> {
    ensure_user_owner(&state, &current, id).await?;

    let email: Option<(String,)> = sqlx::query_as("SELECT email FROM users WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.db)
        .await?;
    let email = email
        .map(|(email,)| email)
        .ok_or_else(|| AppError::NotFound("Pengguna tidak ditemukan.".into()))?;

    sqlx::query("UPDATE users SET mcp_api_token = NULL, updated_at = now() WHERE id = $1")
        .bind(id)
        .execute(&state.db)
        .await?;

    Ok(axum::Json(serde_json::json!({
        "success": true,
        "message": format!("Token MCP pengguna {email} berhasil dicabut."),
    })))
}
