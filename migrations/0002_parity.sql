-- Paritas skema dengan aplikasi Laravel (acuan: 33 migration di branch `laravel`).
-- Idempoten: aman dijalankan berulang pada database yang sudah ada.
--
--   psql "$DATABASE_URL" -f migrations/0002_parity.sql
--
-- Catatan sengaja berbeda dari Laravel (lebih longgar, bukan lebih ketat):
--   * database_connections.username/password dibuat NULL-able. Laravel NOT NULL,
--     tetapi baris lama tanpa kredensial tidak boleh gagal saat migrasi.
--   * Semua `timestamps` tetap tanpa DEFAULT now(), sama seperti Laravel.
--   * Tidak ada FOREIGN KEY pada users.role, sama seperti Laravel (relasi logis saja).

BEGIN;

-- ---------------------------------------------------------------------------
-- database_connections: opsi lanjutan + terowongan SSH
-- ---------------------------------------------------------------------------
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS options text;
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS use_ssh boolean NOT NULL DEFAULT false;
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS ssh_host varchar(255);
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS ssh_port integer NOT NULL DEFAULT 22;
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS ssh_username varchar(255);
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS ssh_auth_type varchar(255) NOT NULL DEFAULT 'password';
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS ssh_password text;
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS ssh_private_key text;
ALTER TABLE database_connections ADD COLUMN IF NOT EXISTS ssh_pid integer;

COMMENT ON COLUMN database_connections.table_filters IS
    'Regex nama tabel yang tidak ditampilkan, dipisah baris baru';

-- ---------------------------------------------------------------------------
-- Reset kata sandi (alur lupa kata sandi + OTP)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS password_reset_tokens (
    email      varchar(255) PRIMARY KEY,
    token      varchar(255) NOT NULL,
    created_at timestamp
);

-- ---------------------------------------------------------------------------
-- Dokumentasi/pengetahuan yang bisa dirujuk asisten
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS documentation (
    id         bigserial PRIMARY KEY,
    title      varchar(255) NOT NULL,
    url        varchar(255) NOT NULL UNIQUE,
    content    text NOT NULL,
    category   varchar(255),
    created_at timestamp,
    updated_at timestamp
);

-- ---------------------------------------------------------------------------
-- Kunci API penyedia AI (rahasia, terenkripsi di kolom api_key)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS ai_api_keys (
    id            bigserial PRIMARY KEY,
    added_by      bigint REFERENCES users(id) ON DELETE SET NULL,
    provider_id   bigint NOT NULL REFERENCES ai_providers(id) ON DELETE CASCADE,
    key_name      varchar(255) NOT NULL,
    api_key       text NOT NULL,
    is_active     boolean NOT NULL DEFAULT true,
    limit_reached boolean NOT NULL DEFAULT false,
    usage_count   bigint NOT NULL DEFAULT 0,
    token_count   bigint NOT NULL DEFAULT 0,
    last_used_at  timestamp,
    created_at    timestamp,
    updated_at    timestamp
);

CREATE INDEX IF NOT EXISTS idx_ai_api_keys_provider ON ai_api_keys (provider_id);

-- Izin model dan kunci per pengguna
CREATE TABLE IF NOT EXISTS user_ai_models (
    id         bigserial PRIMARY KEY,
    user_id    bigint NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    model_id   bigint NOT NULL REFERENCES ai_models(id) ON DELETE CASCADE,
    is_enabled boolean NOT NULL DEFAULT true,
    created_at timestamp,
    updated_at timestamp
);

CREATE UNIQUE INDEX IF NOT EXISTS user_ai_models_unique ON user_ai_models (user_id, model_id);

CREATE TABLE IF NOT EXISTS user_ai_keys (
    id         bigserial PRIMARY KEY,
    user_id    bigint NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    api_key_id bigint NOT NULL REFERENCES ai_api_keys(id) ON DELETE CASCADE,
    is_enabled boolean NOT NULL DEFAULT true,
    created_at timestamp,
    updated_at timestamp
);

CREATE UNIQUE INDEX IF NOT EXISTS user_ai_keys_unique ON user_ai_keys (user_id, api_key_id);

-- ---------------------------------------------------------------------------
-- Batasan data per pengguna (mis. hanya cabangnya sendiri)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS user_table_filters (
    id                     bigserial PRIMARY KEY,
    user_id                bigint NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    database_connection_id bigint NOT NULL REFERENCES database_connections(id) ON DELETE CASCADE,
    table_name             varchar(255) NOT NULL,
    filter_condition       text,
    created_at             timestamp,
    updated_at             timestamp
);

CREATE INDEX IF NOT EXISTS user_table_db_idx
    ON user_table_filters (user_id, database_connection_id, table_name);

COMMENT ON COLUMN user_table_filters.filter_condition IS
    'Syarat penyaring baris, mis. kode_cabang = ''B282''';

-- ---------------------------------------------------------------------------
-- Token akses pribadi (pola Sanctum: hash SHA-256, polimorfik)
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS personal_access_tokens (
    id             bigserial PRIMARY KEY,
    tokenable_type varchar(255) NOT NULL,
    tokenable_id   bigint NOT NULL,
    name           varchar(255) NOT NULL,
    token          varchar(64) NOT NULL UNIQUE,
    abilities      text,
    last_used_at   timestamp,
    expires_at     timestamp,
    created_at     timestamp,
    updated_at     timestamp
);

CREATE INDEX IF NOT EXISTS personal_access_tokens_tokenable_type_tokenable_id_index
    ON personal_access_tokens (tokenable_type, tokenable_id);

-- ---------------------------------------------------------------------------
-- Aturan yang dipelajari asisten dari koreksi pengguna
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS ai_learned_rules (
    id               bigserial PRIMARY KEY,
    category         varchar(50) NOT NULL DEFAULT 'finance',
    trigger_keywords varchar(255) NOT NULL,
    rule_description text NOT NULL,
    sql_hint         text,
    is_active        boolean NOT NULL DEFAULT true,
    learned_from     varchar(100),
    created_at       timestamp,
    updated_at       timestamp
);

CREATE INDEX IF NOT EXISTS ai_learned_rules_category_index ON ai_learned_rules (category);
CREATE INDEX IF NOT EXISTS ai_learned_rules_trigger_keywords_index ON ai_learned_rules (trigger_keywords);
CREATE INDEX IF NOT EXISTS ai_learned_rules_is_active_index ON ai_learned_rules (is_active);

-- ---------------------------------------------------------------------------
-- Tabel bawaan Laravel. Tidak dipakai oleh server Rust, tetapi dipertahankan
-- agar database yang sama tetap bisa dibaca alat Laravel (mis. artisan, tinker)
-- dan agar data sesi/antrean lama tidak hilang.
-- Perhatikan: created_at di jobs/job_batches bertipe integer epoch, BUKAN timestamp.
-- ---------------------------------------------------------------------------
CREATE TABLE IF NOT EXISTS sessions (
    id            varchar(255) PRIMARY KEY,
    user_id       bigint,
    ip_address    varchar(45),
    user_agent    text,
    payload       text NOT NULL,
    last_activity integer NOT NULL
);
CREATE INDEX IF NOT EXISTS sessions_user_id_index ON sessions (user_id);
CREATE INDEX IF NOT EXISTS sessions_last_activity_index ON sessions (last_activity);

CREATE TABLE IF NOT EXISTS cache (
    key        varchar(255) PRIMARY KEY,
    value      text NOT NULL,
    expiration integer NOT NULL
);
CREATE INDEX IF NOT EXISTS cache_expiration_index ON cache (expiration);

CREATE TABLE IF NOT EXISTS cache_locks (
    key        varchar(255) PRIMARY KEY,
    owner      varchar(255) NOT NULL,
    expiration integer NOT NULL
);
CREATE INDEX IF NOT EXISTS cache_locks_expiration_index ON cache_locks (expiration);

CREATE TABLE IF NOT EXISTS jobs (
    id           bigserial PRIMARY KEY,
    queue        varchar(255) NOT NULL,
    payload      text NOT NULL,
    attempts     smallint NOT NULL,
    reserved_at  integer,
    available_at integer NOT NULL,
    created_at   integer NOT NULL
);
CREATE INDEX IF NOT EXISTS jobs_queue_index ON jobs (queue);

CREATE TABLE IF NOT EXISTS job_batches (
    id             varchar(255) PRIMARY KEY,
    name           varchar(255) NOT NULL,
    total_jobs     integer NOT NULL,
    pending_jobs   integer NOT NULL,
    failed_jobs    integer NOT NULL,
    failed_job_ids text NOT NULL,
    options        text,
    cancelled_at   integer,
    created_at     integer NOT NULL,
    finished_at    integer
);

CREATE TABLE IF NOT EXISTS failed_jobs (
    id         bigserial PRIMARY KEY,
    uuid       varchar(255) NOT NULL UNIQUE,
    connection text NOT NULL,
    queue      text NOT NULL,
    payload    text NOT NULL,
    exception  text NOT NULL,
    failed_at  timestamp NOT NULL DEFAULT CURRENT_TIMESTAMP
);

COMMIT;
