export type Role = "user" | "assistant";

export interface SessionUser {
  id: number;
  name: string;
  email: string;
  is_admin: boolean;
  is_super_admin: boolean;
  role: string | null;
}

export interface SessionSummary {
  id: string;
  title: string;
  is_pinned: boolean;
  updated_at: string;
}

export interface HistoryMessage {
  id: number;
  role: Role;
  content: string | null;
  tool_results: string | null;
  created_at: string;
}

export interface SessionDetail {
  session: { id: string; title: string; is_pinned: boolean };
  history: HistoryMessage[];
}

export type ToolStatus = "running" | "success" | "error";

export interface ToolCall {
  id: string;
  name: string;
  arguments: Record<string, unknown>;
  status: ToolStatus;
  result?: ToolResult | null;
}

export interface QueryData {
  columns: string[];
  rows: (string | number | null)[][];
  row_count?: number;
  currency_columns?: string[];
  sql?: string;
}

export interface ToolResult {
  tool_name: string;
  data: QueryData | Record<string, unknown> | string;
  currency_columns?: string[];
  label?: string;
  is_probe?: boolean;
}

export interface ChatMessage {
  id: string;
  role: Role;
  content: string;
  toolCalls: ToolCall[];
  toolResults: ToolResult[];
  createdAt: string;
}

export interface AdminStats {
  users: number;
  sessions: number;
  messages: number;
  databases: number;
  ai_models: number;
}

export interface AdminUser {
  id: number;
  name: string;
  description: string | null;
  email: string;
  role_id: number | null;
  role: string | null;
  is_admin: boolean;
  is_super_admin: boolean;
  added_by: number | null;
  added_by_name: string | null;
  max_tokens: number;
  analysis_scope_limited: boolean;
  is_online: boolean;
  last_seen_at: string | null;
  created_at: string | null;
  ai_model_ids: number[];
  ai_key_ids: number[];
  manager_ids: number[];
  has_mcp_token: boolean;
}

export interface AdminUserStats {
  total: number;
  online: number;
  offline: number;
}

export interface AdminKey {
  id: number;
  key_name: string;
  provider_id: number;
  provider: string;
  limit_reached: boolean;
  usage_count: number;
}

/** Jawaban halaman pengguna: baris, pilihan formulir, dan ringkasan jumlah. */
export interface AdminUserPage {
  items: AdminUser[];
  total: number;
  page: number;
  per_page: number;
  roles: AdminRole[];
  models: AdminModel[];
  keys: AdminKey[];
  admins: { id: number; name: string }[];
  stats: AdminUserStats;
}

export interface AdminRole {
  id: number;
  name: string;
  description: string | null;
}

export interface RolePermission {
  id: number;
  database_code: string | null;
  schema_name: string | null;
  table_name: string;
}

export interface AvailableTable {
  database_code: string;
  database_name: string;
  schema_name: string;
  table_name: string;
  table_type: string;
}

export interface AdminDatabase {
  id: number;
  name: string;
  code: string;
  driver: string;
  driver_label: string | null;
  driver_supported: boolean;
  host: string | null;
  database: string;
  is_active: boolean;
  is_default: boolean;
  last_tested_at: string | null;
  test_status: string | null;
  schema: string | null;
  username: string | null;
  table_filters: string | null;
  ssl_mode: string | null;
  connection_timeout: number | null;
  description: string | null;
  use_ssh: boolean;
  ssh_host: string | null;
  ssh_port: number | null;
  ssh_username: string | null;
  ssh_auth_type: string | null;
  has_password: boolean;
  has_ssh_password: boolean;
  has_ssh_key: boolean;
}

export interface DatabaseTestAllItem {
  id: number;
  name: string;
  code: string;
  driver: string;
  host: string | null;
  database: string;
  success: boolean;
  version: string | null;
  error: string | null;
  response_time_ms: number;
  test_status: string;
}

export interface DatabaseTestAllResult {
  total: number;
  healthy: number;
  unhealthy: number;
  databases: DatabaseTestAllItem[];
}

export interface AvailableAiModel {
  id: number;
  model_name: string;
  display_name: string;
  provider_code: string;
  provider_name: string;
}

export interface TestConnectionResult {
  ok: boolean;
  driver: string;
  version: string | null;
  table_count: number | null;
  message: string;
}

export interface AdminModel {
  id: number;
  model_name: string;
  display_name: string;
  provider: string;
  is_active: boolean;
}

export interface AiKeyInfo {
  id: number;
  provider_id: number;
  key_name: string;
  added_by: number | null;
  added_by_name: string | null;
  is_active: boolean;
  limit_reached: boolean;
  usage_count: number;
  token_count: number;
  last_used_at: string | null;
  has_key: boolean;
}

export interface AiModelInfo {
  id: number;
  provider_id: number;
  model_name: string;
  display_name: string;
  is_active: boolean;
}

export interface AiProvider {
  id: number;
  name: string;
  code: string;
  base_url: string | null;
  is_active: boolean;
  is_built_in: boolean;
  models: AiModelInfo[];
  keys: AiKeyInfo[];
}

/** Hasil pemeriksaan satu kunci API. */
export interface AiHealthCheck {
  status: string;
  message: string;
  http_status: number;
  latency_ms: number;
  info: Record<string, string>;
  error_detail: string | null;
}
