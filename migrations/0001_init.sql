-- Skema aplikasi DarkoAI versi Rust.
-- Hanya berisi tabel yang dipakai oleh irisan vertikal: auth, chat, dan admin.
-- Jalankan pada database aplikasi (bukan database yang dianalisis chatbot).
--
--   psql "$DATABASE_URL" -f migrations/0001_init.sql

BEGIN;

-- users dibuat lebih dulu karena roles.added_by dan users.added_by saling merujuk.
CREATE TABLE IF NOT EXISTS users (
    id                    bigserial PRIMARY KEY,
    added_by              bigint REFERENCES users(id) ON DELETE SET NULL,
    name                  varchar(255) NOT NULL,
    description           text,
    email                 varchar(255) NOT NULL UNIQUE,
    erp_user_id           varchar(255),
    email_verified_at     timestamp,
    password              varchar(255) NOT NULL,
    role                  integer,
    is_admin              boolean NOT NULL DEFAULT false,
    is_super_admin        boolean NOT NULL DEFAULT false,
    max_tokens            integer NOT NULL DEFAULT 32768,
    analysis_scope_limited boolean NOT NULL DEFAULT true,
    mcp_api_token         varchar(64) UNIQUE,
    remember_token        varchar(100),
    last_seen_at          timestamp,
    created_at            timestamp,
    updated_at            timestamp
);

CREATE INDEX IF NOT EXISTS idx_users_role ON users (role);
CREATE INDEX IF NOT EXISTS idx_users_added_by ON users (added_by);
CREATE INDEX IF NOT EXISTS idx_users_email_lower ON users (lower(email));

CREATE TABLE IF NOT EXISTS roles (
    id          bigserial PRIMARY KEY,
    added_by    bigint REFERENCES users(id) ON DELETE SET NULL,
    name        varchar(255) NOT NULL UNIQUE,
    description varchar(255),
    created_at  timestamp,
    updated_at  timestamp
);

CREATE TABLE IF NOT EXISTS user_managers (
    user_id  bigint NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    admin_id bigint NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    PRIMARY KEY (user_id, admin_id)
);

CREATE TABLE IF NOT EXISTS chat_sessions (
    id         bigserial PRIMARY KEY,
    user_id    bigint NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    title      varchar(255) NOT NULL,
    is_pinned  boolean NOT NULL DEFAULT false,
    created_at timestamp,
    updated_at timestamp
);

CREATE INDEX IF NOT EXISTS idx_chat_sessions_user_created ON chat_sessions (user_id, created_at);
CREATE INDEX IF NOT EXISTS idx_chat_sessions_pinned_updated ON chat_sessions (user_id, is_pinned DESC, updated_at DESC);

CREATE TABLE IF NOT EXISTS chat_messages (
    id              bigserial PRIMARY KEY,
    chat_session_id bigint NOT NULL REFERENCES chat_sessions(id) ON DELETE CASCADE,
    role            varchar(255) NOT NULL,
    content         text,
    tool_results    text,
    created_at      timestamp,
    updated_at      timestamp
);

CREATE INDEX IF NOT EXISTS idx_chat_messages_session_created ON chat_messages (chat_session_id, created_at);
CREATE INDEX IF NOT EXISTS idx_chat_messages_role ON chat_messages (role);

CREATE TABLE IF NOT EXISTS database_connections (
    id                 bigserial PRIMARY KEY,
    added_by           bigint REFERENCES users(id) ON DELETE SET NULL,
    name               text NOT NULL,
    code               varchar(255) NOT NULL UNIQUE,
    driver             varchar(255) NOT NULL DEFAULT 'pgsql',
    host               text,
    port               integer NOT NULL DEFAULT 5432,
    database           varchar(255) NOT NULL,
    username           varchar(255),
    password           text,
    schema             varchar(255) NOT NULL DEFAULT 'public',
    table_filters      text,
    ssl_mode           varchar(255),
    connection_timeout integer NOT NULL DEFAULT 30,
    description        text,
    is_active          boolean NOT NULL DEFAULT true,
    is_default         boolean NOT NULL DEFAULT false,
    last_tested_at     timestamp,
    test_status        varchar(255),
    created_at         timestamp,
    updated_at         timestamp
);

CREATE UNIQUE INDEX IF NOT EXISTS database_connections_name_unique ON database_connections (name);

CREATE TABLE IF NOT EXISTS ai_providers (
    id         bigserial PRIMARY KEY,
    name       varchar(255) NOT NULL,
    code       varchar(255) NOT NULL UNIQUE,
    base_url   varchar(255),
    is_active  boolean NOT NULL DEFAULT true,
    created_at timestamp,
    updated_at timestamp
);

CREATE TABLE IF NOT EXISTS ai_models (
    id           bigserial PRIMARY KEY,
    provider_id  bigint NOT NULL REFERENCES ai_providers(id) ON DELETE CASCADE,
    model_name   varchar(255) NOT NULL,
    display_name varchar(255) NOT NULL,
    is_active    boolean NOT NULL DEFAULT true,
    created_at   timestamp,
    updated_at   timestamp
);

CREATE TABLE IF NOT EXISTS role_permissions (
    id            bigserial PRIMARY KEY,
    role_id       bigint NOT NULL REFERENCES roles(id) ON DELETE CASCADE,
    database_code varchar(50),
    schema_name   varchar(100),
    table_name    varchar(255) NOT NULL,
    created_at    timestamp,
    updated_at    timestamp
);

CREATE UNIQUE INDEX IF NOT EXISTS role_db_schema_table_unique
    ON role_permissions (role_id, database_code, schema_name, table_name);

COMMIT;
