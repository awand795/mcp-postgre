import { useEffect, useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useToast } from "../components/ToastProvider";

export interface FilterRule {
  column: string;
  operator: string;
  value: string;
  logic: string;
}

interface AllowedTable {
  db_id: number;
  db_name: string;
  db_code: string;
  table_name: string;
  schema: string | null;
  rules: FilterRule[];
}

interface FilterData {
  tables: AllowedTable[];
  filter_count: number;
}

interface PreviewResult {
  success: boolean;
  error?: string;
  total?: string | number;
  columns?: string[];
  rows?: Record<string, unknown>[];
  sql_preview?: string;
}

interface ColumnItem {
  name: string;
  type: string;
}

const OPERATORS = ["=", "!=", "<>", ">", "<", ">=", "<=", "LIKE", "ILIKE", "IN", "NOT IN"];

function tableKey(table: AllowedTable): string {
  return `${table.db_id}::${table.table_name}`;
}

function newRule(): FilterRule {
  return { column: "", operator: "=", value: "", logic: "AND" };
}

export function TableFilterPanel({
  userId,
  userName,
  onClose,
}: {
  userId: number;
  userName: string;
  onClose: () => void;
}) {
  const toast = useToast();
  const queryClient = useQueryClient();
  const [selectedKey, setSelectedKey] = useState<string | null>(null);
  const [drafts, setDrafts] = useState<Record<string, FilterRule[]>>({});
  const [preview, setPreview] = useState<PreviewResult | null>(null);
  const [copySearch, setCopySearch] = useState("");
  const [copyCandidates, setCopyCandidates] = useState<
    { id: number; name: string; email: string }[]
  >([]);
  const [copySource, setCopySource] = useState<number | null>(null);

  const filters = useQuery({
    queryKey: ["admin", "table-filters", userId],
    queryFn: () => api<FilterData>(`/admin/users/${userId}/table-filters`),
  });

  const tables = useMemo(() => filters.data?.tables ?? [], [filters.data]);

  useEffect(() => {
    if (!filters.data) return;
    const next: Record<string, FilterRule[]> = {};
    for (const table of filters.data.tables) {
      next[tableKey(table)] = (table.rules ?? []).map((rule) => ({
        column: rule.column ?? "",
        operator: rule.operator ?? "=",
        value: rule.value ?? "",
        logic: rule.logic ?? "AND",
      }));
    }
    setDrafts(next);
    setSelectedKey((current) => {
      if (current && filters.data.tables.some((table) => tableKey(table) === current)) {
        return current;
      }
      const first = filters.data.tables[0];
      return first ? tableKey(first) : null;
    });
    setPreview(null);
  }, [filters.data]);

  const selected = tables.find((table) => tableKey(table) === selectedKey) ?? null;

  const columns = useQuery({
    queryKey: [
      "admin",
      "table-columns",
      selected?.db_id,
      selected?.schema,
      selected?.table_name,
    ],
    queryFn: () => {
      const params = new URLSearchParams({
        db_id: String(selected!.db_id),
        table_name: selected!.table_name,
      });
      if (selected?.schema) params.set("schema", selected.schema);
      return api<{ columns: ColumnItem[] }>(`/admin/users/table-columns?${params.toString()}`);
    },
    enabled: selected !== null,
  });

  const rulesOf = (key: string): FilterRule[] => drafts[key] ?? [];

  const setRules = (key: string, rules: FilterRule[]) => {
    setDrafts((current) => ({ ...current, [key]: rules }));
    setPreview(null);
  };

  const save = useMutation({
    mutationFn: () =>
      api<{ success: boolean }>(`/admin/users/${userId}/table-filters`, {
        method: "POST",
        body: JSON.stringify({
          filters: tables.map((table) => ({
            db_id: table.db_id,
            table_name: table.table_name,
            rules: rulesOf(tableKey(table)),
          })),
        }),
      }),
    onSuccess: () => {
      toast.push("Aturan penyaring disimpan.");
      setPreview(null);
      queryClient.invalidateQueries({ queryKey: ["admin", "table-filters", userId] });
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const runPreview = useMutation({
    mutationFn: () => {
      if (!selected) throw new Error("Pilih tabel lebih dulu.");
      return api<PreviewResult>("/admin/users/preview-filter", {
        method: "POST",
        body: JSON.stringify({
          db_id: selected.db_id,
          table_name: selected.table_name,
          schema: selected.schema,
          rules: rulesOf(tableKey(selected)),
        }),
      });
    },
    onSuccess: (result) => {
      setPreview(result);
      if (!result.success && result.error) toast.push(result.error, "error");
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const searchUsers = useMutation({
    mutationFn: () => {
      const params = new URLSearchParams({ exclude_id: String(userId) });
      if (copySearch.trim()) params.set("search", copySearch.trim());
      return api<{ items: { id: number; name: string; email: string }[] }>(
        `/admin/users/search-ajax?${params.toString()}`,
      );
    },
    onSuccess: (result) => {
      setCopyCandidates(result.items);
      if (result.items.length === 0) toast.push("Tidak ada pengguna yang cocok.");
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const copyFilters = useMutation({
    mutationFn: () => {
      if (copySource === null) throw new Error("Pilih pengguna sumber lebih dulu.");
      return api<{ success: boolean; message?: string }>(
        `/admin/users/${userId}/copy-filters`,
        {
          method: "POST",
          body: JSON.stringify({ source_user_id: copySource }),
        },
      );
    },
    onSuccess: (result) => {
      toast.push(result.message ?? "Aturan penyaring disalin.");
      setCopyCandidates([]);
      setCopySource(null);
      setCopySearch("");
      queryClient.invalidateQueries({ queryKey: ["admin", "table-filters", userId] });
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const selectedRules = selected ? rulesOf(tableKey(selected)) : [];
  const columnNames = (columns.data?.columns ?? []).map((column) => column.name);
  const datalistId = `tf-columns-${userId}`;

  return (
    <section className="sheet p-5">
      <div className="flex flex-wrap items-start justify-between gap-3">
        <div>
          <h2 className="text-[0.9375rem] font-semibold text-ink">
            Aturan data untuk {userName}
          </h2>
          <p className="mt-1 text-[0.8125rem] text-muted">
            Batasi baris yang boleh dilihat pengguna ini pada tiap tabel.
          </p>
        </div>
        <button type="button" onClick={onClose} className="btn-quiet">
          Tutup
        </button>
      </div>

      {filters.isLoading && <p className="mt-4 text-[0.875rem] text-faint">Memuat…</p>}
      {filters.isError && (
        <p className="mt-4 text-[0.875rem] text-danger">
          {(filters.error as Error).message}
        </p>
      )}

      {filters.data && tables.length === 0 && (
        <p className="mt-4 text-[0.875rem] text-muted">
          Peran pengguna ini belum memiliki izin tabel.
        </p>
      )}

      {tables.length > 0 && (
        <div className="mt-4 grid gap-4 md:grid-cols-[minmax(0,15rem)_minmax(0,1fr)]">
          <div className="scroll-thin max-h-96 overflow-y-auto rounded-lg border border-line">
            {tables.map((table) => {
              const key = tableKey(table);
              const active = key === selectedKey;
              const count = (drafts[key] ?? []).filter(
                (rule) => rule.column.trim() && rule.value.trim(),
              ).length;
              return (
                <button
                  key={key}
                  type="button"
                  onClick={() => {
                    setSelectedKey(key);
                    setPreview(null);
                  }}
                  className={`block w-full border-b border-line/70 px-3 py-2 text-left text-[0.8125rem] last:border-0 ${
                    active ? "bg-accent-soft text-ink" : "text-ink-soft hover:bg-canvas"
                  }`}
                >
                  <span className="block font-medium">{table.table_name}</span>
                  <span className="block text-[0.75rem] text-faint">
                    {table.db_name}
                    {count > 0 ? ` · ${count} aturan` : ""}
                  </span>
                </button>
              );
            })}
          </div>

          {selected && (
            <div className="min-w-0">
              <div className="flex flex-wrap items-center justify-between gap-2">
                <div>
                  <h3 className="text-[0.875rem] font-semibold text-ink">
                    {selected.table_name}
                  </h3>
                  <p className="text-[0.75rem] text-faint">
                    {selected.db_name}
                    {selected.schema ? ` · ${selected.schema}` : ""}
                  </p>
                </div>
                <button
                  type="button"
                  onClick={() =>
                    setRules(tableKey(selected), [...selectedRules, newRule()])
                  }
                  className="btn-quiet"
                >
                  Tambah aturan
                </button>
              </div>

              <datalist id={datalistId}>
                {columnNames.map((name) => (
                  <option key={name} value={name} />
                ))}
              </datalist>

              {selectedRules.length === 0 && (
                <p className="mt-3 text-[0.8125rem] text-faint">
                  Belum ada aturan. Semua baris tabel ini terlihat.
                </p>
              )}

              <div className="mt-3 grid gap-2">
                {selectedRules.map((rule, index) => (
                  <div key={index} className="flex flex-wrap items-center gap-2">
                    {index > 0 && (
                      <select
                        value={rule.logic}
                        onChange={(event) => {
                          const next = [...selectedRules];
                          next[index] = { ...rule, logic: event.target.value };
                          setRules(tableKey(selected), next);
                        }}
                        aria-label="Logika"
                        className="field w-auto"
                      >
                        <option value="AND">DAN</option>
                        <option value="OR">ATAU</option>
                      </select>
                    )}
                    <input
                      list={datalistId}
                      value={rule.column}
                      onChange={(event) => {
                        const next = [...selectedRules];
                        next[index] = { ...rule, column: event.target.value };
                        setRules(tableKey(selected), next);
                      }}
                      placeholder="Kolom"
                      aria-label="Kolom"
                      className="field min-w-0 flex-1"
                    />
                    <select
                      value={rule.operator}
                      onChange={(event) => {
                        const next = [...selectedRules];
                        next[index] = { ...rule, operator: event.target.value };
                        setRules(tableKey(selected), next);
                      }}
                      aria-label="Operator"
                      className="field w-auto"
                    >
                      {OPERATORS.map((operator) => (
                        <option key={operator} value={operator}>
                          {operator}
                        </option>
                      ))}
                    </select>
                    <input
                      value={rule.value}
                      onChange={(event) => {
                        const next = [...selectedRules];
                        next[index] = { ...rule, value: event.target.value };
                        setRules(tableKey(selected), next);
                      }}
                      placeholder={
                        rule.operator === "IN" || rule.operator === "NOT IN"
                          ? "Nilai, pisahkan dengan koma"
                          : "Nilai"
                      }
                      aria-label="Nilai"
                      className="field min-w-0 flex-1"
                    />
                    <button
                      type="button"
                      onClick={() =>
                        setRules(
                          tableKey(selected),
                          selectedRules.filter((_, at) => at !== index),
                        )
                      }
                      className="btn-quiet text-danger"
                    >
                      Hapus
                    </button>
                  </div>
                ))}
              </div>

              <div className="mt-4 flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() => runPreview.mutate()}
                  disabled={runPreview.isPending}
                  className="btn-quiet disabled:opacity-50"
                >
                  {runPreview.isPending ? "Mencoba…" : "Pratinjau"}
                </button>
                <button
                  type="button"
                  onClick={() => save.mutate()}
                  disabled={save.isPending}
                  className="btn-primary disabled:opacity-50"
                >
                  {save.isPending ? "Menyimpan…" : "Simpan aturan"}
                </button>
              </div>

              {preview && preview.success && (
                <div className="mt-4 rounded-lg border border-line p-3">
                  <p className="text-[0.8125rem] text-muted">
                    {preview.total ?? 0} baris cocok. Menampilkan{" "}
                    {preview.rows?.length ?? 0} baris pertama.
                  </p>
                  {preview.sql_preview && (
                    <code className="mt-2 block break-all rounded bg-canvas px-2 py-1 font-mono text-[0.75rem] text-ink">
                      {preview.sql_preview}
                    </code>
                  )}
                  {preview.columns && preview.columns.length > 0 && (
                    <div className="scroll-thin mt-2 overflow-x-auto">
                      <table className="w-full border-collapse text-[0.75rem]">
                        <thead>
                          <tr className="border-b border-line">
                            {preview.columns.map((column) => (
                              <th key={column} className="px-2 py-1.5 text-left font-semibold text-muted">
                                {column}
                              </th>
                            ))}
                          </tr>
                        </thead>
                        <tbody>
                          {(preview.rows ?? []).map((row, index) => (
                            <tr key={index} className="border-b border-line/60 last:border-0">
                              {preview.columns!.map((column) => (
                                <td key={column} className="px-2 py-1.5 text-ink-soft">
                                  {row[column] === null || row[column] === undefined
                                    ? "—"
                                    : String(row[column])}
                                </td>
                              ))}
                            </tr>
                          ))}
                        </tbody>
                      </table>
                    </div>
                  )}
                </div>
              )}
            </div>
          )}
        </div>
      )}

      <div className="mt-5 border-t border-line/70 pt-4">
        <h3 className="text-[0.8125rem] font-semibold text-ink">
          Salin aturan dari pengguna lain
        </h3>
        <p className="mt-0.5 text-[0.75rem] text-faint">
          Seluruh aturan pengguna ini akan ditimpa dengan aturan dari pengguna sumber.
        </p>
        <div className="mt-2 flex flex-wrap gap-2">
          <input
            value={copySearch}
            onChange={(event) => setCopySearch(event.target.value)}
            placeholder="Cari nama atau email"
            aria-label="Cari pengguna sumber"
            className="field min-w-0 flex-1"
          />
          <button
            type="button"
            onClick={() => searchUsers.mutate()}
            disabled={searchUsers.isPending}
            className="btn-quiet disabled:opacity-50"
          >
            {searchUsers.isPending ? "Mencari…" : "Cari"}
          </button>
        </div>
        {copyCandidates.length > 0 && (
          <div className="mt-2 grid gap-1">
            {copyCandidates.map((item) => (
              <label key={item.id} className="flex cursor-pointer items-center gap-2 text-[0.8125rem]">
                <input
                  type="radio"
                  name="copy-source"
                  checked={copySource === item.id}
                  onChange={() => setCopySource(item.id)}
                  className="h-4 w-4 accent-[#1f6f4f]"
                />
                <span className="text-ink">{item.name}</span>
                <span className="text-faint">{item.email}</span>
              </label>
            ))}
            <div className="mt-1">
              <button
                type="button"
                onClick={() => copyFilters.mutate()}
                disabled={copySource === null || copyFilters.isPending}
                className="btn-quiet disabled:opacity-50"
              >
                {copyFilters.isPending ? "Menyalin…" : "Salin aturan"}
              </button>
            </div>
          </div>
        )}
      </div>
    </section>
  );
}
