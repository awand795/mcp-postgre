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
  email: string;
  role_id: number | null;
  role: string | null;
  is_admin: boolean;
  is_super_admin: boolean;
  created_at: string | null;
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
