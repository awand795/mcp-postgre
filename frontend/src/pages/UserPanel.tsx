import { useMemo, useRef, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api, downloadGet } from "../lib/api";
import { formatDate } from "../lib/format";
import type { AdminUser, AdminUserPage } from "../lib/types";
import { useToast } from "../components/ToastProvider";
import { TableFilterPanel } from "./TableFilterPanel";

/** Nilai formulir. Semua teks disimpan apa adanya agar pengguna bisa mengosongkan. */
interface FormState {
  id: number | null;
  name: string;
  description: string;
  email: string;
  password: string;
  role: string;
  isAdmin: boolean;
  isSuperAdmin: boolean;
  addedBy: string;
  maxTokens: string;
  scopeLimited: boolean;
  aiModels: number[];
  aiKeys: number[];
  managers: number[];
}

function emptyForm(roleId: number | null): FormState {
  return {
    id: null,
    name: "",
    description: "",
    email: "",
    password: "",
    role: roleId ? String(roleId) : "",
    isAdmin: false,
    isSuperAdmin: false,
    addedBy: "",
    maxTokens: "32768",
    scopeLimited: true,
    aiModels: [],
    aiKeys: [],
    managers: [],
  };
}

function formOf(user: AdminUser): FormState {
  return {
    id: user.id,
    name: user.name,
    description: user.description ?? "",
    email: user.email,
    password: "",
    role: user.role_id ? String(user.role_id) : "",
    isAdmin: user.is_admin,
    isSuperAdmin: user.is_super_admin,
    addedBy: user.added_by ? String(user.added_by) : "",
    maxTokens: String(user.max_tokens),
    scopeLimited: user.analysis_scope_limited,
    aiModels: [...user.ai_model_ids],
    aiKeys: [...user.ai_key_ids],
    managers: [...user.manager_ids],
  };
}

/** Kotak centang sederhana dengan label dan keterangan pendek. */
function Check({
  checked,
  onChange,
  label,
  hint,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
  hint?: string;
}) {
  return (
    <label className="flex cursor-pointer items-start gap-2.5 py-1">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="mt-0.5 h-4 w-4 shrink-0 accent-[#1f6f4f]"
      />
      <span className="min-w-0">
        <span className="block text-[0.875rem] text-ink">{label}</span>
        {hint && <span className="block text-[0.75rem] leading-snug text-faint">{hint}</span>}
      </span>
    </label>
  );
}

export function UserPanel() {
  const queryClient = useQueryClient();
  const toast = useToast();
  const [search, setSearch] = useState("");
  const [roleFilter, setRoleFilter] = useState("");
  const [statusFilter, setStatusFilter] = useState("");
  const [page, setPage] = useState(1);
  const [form, setForm] = useState<FormState | null>(null);
  const [revealed, setRevealed] = useState<{ email: string; token: string } | null>(null);
  const [filterUser, setFilterUser] = useState<{ id: number; name: string } | null>(null);
  const importInput = useRef<HTMLInputElement>(null);

  const importUsers = useMutation({
    mutationFn: (file: File) => {
      const body = new FormData();
      body.append("file", file);
      return api<{ message?: string; imported?: number }>("/admin/users/import", {
        method: "POST",
        body,
      });
    },
    onSuccess: (result) => {
      toast.push(result.message ?? "Pengguna berhasil diimpor.");
      queryClient.invalidateQueries({ queryKey: ["admin", "users"] });
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const params = new URLSearchParams({ page: String(page), per_page: "10" });
  if (search.trim()) params.set("search", search.trim());
  if (roleFilter) params.set("role_filter", roleFilter);
  if (statusFilter) params.set("status_filter", statusFilter);

  const users = useQuery({
    queryKey: ["admin", "users", params.toString()],
    queryFn: () => api<AdminUserPage>(`/admin/users?${params.toString()}`),
  });

  const data = users.data;
  const totalPages = data ? Math.max(1, Math.ceil(data.total / data.per_page)) : 1;

  // Satu mutasi untuk simpan, karena tambah dan ubah memakai formulir yang sama.
  const save = useMutation({
    mutationFn: async (state: FormState) => {
      const body: Record<string, unknown> = {
        name: state.name.trim(),
        description: state.description.trim() || null,
        email: state.email.trim(),
        role: state.role ? Number(state.role) : null,
        is_admin: state.isAdmin,
        is_super_admin: state.isSuperAdmin,
        max_tokens: Number(state.maxTokens) || 32768,
        analysis_scope_limited: state.scopeLimited,
        added_by: state.addedBy ? Number(state.addedBy) : null,
        ai_models: state.aiModels,
        ai_keys: state.aiKeys,
        managers: state.managers,
      };
      if (state.password.trim()) body.password = state.password;

      return api<{ id?: number; message?: string }>(
        state.id === null ? "/admin/users" : `/admin/users/${state.id}`,
        {
          method: state.id === null ? "POST" : "PUT",
          body: JSON.stringify(body),
        },
      );
    },
    onSuccess: (result, state) => {
      toast.push(result.message ?? "Perubahan tersimpan.");
      setForm(null);
      queryClient.invalidateQueries({ queryKey: ["admin", "users"] });
      void state;
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const remove = useMutation({
    mutationFn: (id: number) => api<{ message?: string }>(`/admin/users/${id}`, { method: "DELETE" }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Pengguna dihapus.");
      setForm(null);
      queryClient.invalidateQueries({ queryKey: ["admin", "users"] });
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const makeToken = useMutation({
    mutationFn: (id: number) =>
      api<{ mcp_api_token: string; message?: string }>(`/admin/users/${id}/mcp-token`, {
        method: "POST",
      }),
    onSuccess: (result, id) => {
      const email = data?.items.find((item) => item.id === id)?.email ?? "";
      setRevealed({ email, token: result.mcp_api_token });
      toast.push("Token akses dibuat. Salin sekarang.");
      queryClient.invalidateQueries({ queryKey: ["admin", "users"] });
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const dropToken = useMutation({
    mutationFn: (id: number) =>
      api<{ message?: string }>(`/admin/users/${id}/mcp-token`, { method: "DELETE" }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Token akses dicabut.");
      setRevealed(null);
      queryClient.invalidateQueries({ queryKey: ["admin", "users"] });
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const modelName = useMemo(() => {
    const map = new Map<number, string>();
    data?.models.forEach((item) => map.set(item.id, item.display_name || item.model_name));
    return map;
  }, [data]);

  return (
    <div className="grid gap-4">
      <section className="sheet p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-[0.9375rem] font-semibold text-ink">Pengguna</h2>
            <p className="mt-1 text-[0.8125rem] text-muted">
              Siapa saja yang bisa memakai darkotech AI, dan data apa yang boleh mereka lihat.
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() =>
                void downloadGet("/admin/users/export", "users.xlsx").catch((error: Error) =>
                  toast.push(error.message, "error"),
                )
              }
              className="btn-quiet"
            >
              Unduh daftar
            </button>
            <button
              type="button"
              onClick={() =>
                void downloadGet("/admin/users/template", "user-template.xlsx").catch(
                  (error: Error) => toast.push(error.message, "error"),
                )
              }
              className="btn-quiet"
            >
              Template
            </button>
            <button
              type="button"
              onClick={() => importInput.current?.click()}
              disabled={importUsers.isPending}
              className="btn-quiet disabled:opacity-50"
            >
              {importUsers.isPending ? "Mengimpor…" : "Impor"}
            </button>
            <input
              ref={importInput}
              type="file"
              accept=".xlsx,.xls,.csv"
              className="hidden"
              onChange={(event) => {
                const file = event.target.files?.[0];
                event.target.value = "";
                if (file) importUsers.mutate(file);
              }}
            />
            <button
              type="button"
              onClick={() => setForm(emptyForm(data?.roles[0]?.id ?? null))}
              className="btn-primary"
            >
              Tambah pengguna
            </button>
          </div>
        </div>

        {data && (
          <div className="mt-4 flex flex-wrap items-center gap-2 text-[0.8125rem]">
            <span className="chip">{data.stats.total} pengguna</span>
            <span className="chip chip-accent">{data.stats.online} sedang aktif</span>
            <span className="chip">{data.stats.offline} tidak aktif</span>
          </div>
        )}

        <div className="mt-4 flex flex-wrap gap-2">
          <input
            value={search}
            onChange={(event) => {
              setSearch(event.target.value);
              setPage(1);
            }}
            placeholder="Cari nama atau email"
            aria-label="Cari pengguna"
            className="field min-w-0 flex-1"
          />
          <select
            value={roleFilter}
            onChange={(event) => {
              setRoleFilter(event.target.value);
              setPage(1);
            }}
            aria-label="Saring menurut peran"
            className="field w-auto"
          >
            <option value="">Semua peran</option>
            {data?.roles.map((role) => (
              <option key={role.id} value={role.id}>
                {role.name}
              </option>
            ))}
          </select>
          <select
            value={statusFilter}
            onChange={(event) => {
              setStatusFilter(event.target.value);
              setPage(1);
            }}
            aria-label="Saring menurut keaktifan"
            className="field w-auto"
          >
            <option value="">Semua status</option>
            <option value="online">Sedang aktif</option>
            <option value="offline">Tidak aktif</option>
          </select>
        </div>
      </section>

      {users.isLoading && <p className="text-[0.875rem] text-faint">Memuat…</p>}
      {users.isError && (
        <p className="text-[0.875rem] text-danger">{(users.error as Error).message}</p>
      )}

      {data && data.items.length === 0 && (
        <p className="text-[0.875rem] text-muted">Belum ada pengguna yang cocok.</p>
      )}

      {data && data.items.length > 0 && (
        <section className="sheet overflow-hidden">
          <div className="scroll-thin overflow-x-auto">
            <table className="w-full border-collapse text-[0.875rem]">
              <thead>
                <tr className="border-b border-line bg-surface/60">
                  <th className="px-4 py-2.5 text-left font-semibold text-muted">Nama</th>
                  <th className="px-4 py-2.5 text-left font-semibold text-muted">Peran</th>
                  <th className="px-4 py-2.5 text-left font-semibold text-muted">Model AI</th>
                  <th className="px-4 py-2.5 text-left font-semibold text-muted">Status</th>
                  <th className="px-4 py-2.5" />
                </tr>
              </thead>
              <tbody>
                {data.items.map((item) => (
                  <tr key={item.id} className="border-b border-line/60 last:border-0">
                    <td className="px-4 py-3">
                      <span className="flex items-center gap-1.5">
                        <span className="font-medium text-ink">{item.name}</span>
                        {item.is_super_admin && (
                          <span className="chip chip-accent">Admin utama</span>
                        )}
                        {!item.is_super_admin && item.is_admin && <span className="chip">Admin</span>}
                      </span>
                      <span className="mt-0.5 block text-[0.75rem] text-faint">{item.email}</span>
                      {item.description && (
                        <span className="mt-0.5 block text-[0.75rem] text-muted">
                          {item.description}
                        </span>
                      )}
                    </td>
                    <td className="px-4 py-3 text-ink-soft">{item.role ?? "—"}</td>
                    <td className="px-4 py-3 text-muted">
                      {item.ai_model_ids.length === 0
                        ? "—"
                        : item.ai_model_ids.map((id) => modelName.get(id) ?? "Model").join(", ")}
                    </td>
                    <td className="px-4 py-3">
                      {item.is_online ? (
                        <span className="chip chip-accent">Aktif</span>
                      ) : (
                        <span className="text-[0.75rem] text-faint">
                          {item.last_seen_at ? formatDate(item.last_seen_at) : "Belum pernah masuk"}
                        </span>
                      )}
                    </td>
                    <td className="px-4 py-3 text-right">
                      <button
                        type="button"
                        onClick={() => setFilterUser({ id: item.id, name: item.name })}
                        className="btn-quiet"
                      >
                        Aturan data
                      </button>
                      <button
                        type="button"
                        onClick={() => setForm(formOf(item))}
                        className="btn-quiet"
                      >
                        Ubah
                      </button>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>

          <div className="flex items-center justify-between gap-2 border-t border-line px-4 py-2.5">
            <span className="text-[0.75rem] text-faint">
              Halaman {data.page} dari {totalPages}
            </span>
            <div className="flex gap-1">
              <button
                type="button"
                onClick={() => setPage((value) => Math.max(1, value - 1))}
                disabled={data.page <= 1}
                className="btn-quiet disabled:opacity-40"
              >
                Sebelumnya
              </button>
              <button
                type="button"
                onClick={() => setPage((value) => Math.min(totalPages, value + 1))}
                disabled={data.page >= totalPages}
                className="btn-quiet disabled:opacity-40"
              >
                Berikutnya
              </button>
            </div>
          </div>
        </section>
      )}

      {filterUser && (
        <TableFilterPanel
          key={filterUser.id}
          userId={filterUser.id}
          userName={filterUser.name}
          onClose={() => setFilterUser(null)}
        />
      )}

      {revealed && (
        <section className="sheet p-5">
          <h2 className="text-[0.9375rem] font-semibold text-ink">Token akses asisten</h2>
          <p className="mt-1 text-[0.8125rem] text-muted">
            Untuk {revealed.email}. Salin sekarang — nilai ini tidak ditampilkan lagi.
          </p>
          <code className="mt-3 block break-all rounded-lg bg-canvas px-3 py-2 font-mono text-[0.75rem] text-ink">
            {revealed.token}
          </code>
          <button type="button" onClick={() => setRevealed(null)} className="btn-quiet mt-3">
            Tutup
          </button>
        </section>
      )}

      {form && data && (
        <section className="sheet p-5">
          <h2 className="text-[0.9375rem] font-semibold text-ink">
            {form.id === null ? "Pengguna baru" : `Ubah ${form.name}`}
          </h2>

          <div className="mt-4 grid gap-3 sm:grid-cols-2">
            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">Nama</span>
              <input
                value={form.name}
                onChange={(event) => setForm({ ...form, name: event.target.value })}
                className="field w-full"
                autoComplete="off"
              />
            </label>

            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">Email</span>
              <input
                value={form.email}
                onChange={(event) => setForm({ ...form, email: event.target.value })}
                className="field w-full"
                inputMode="email"
                autoComplete="off"
              />
            </label>

            <label className="block sm:col-span-2">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                Keterangan
              </span>
              <input
                value={form.description}
                onChange={(event) => setForm({ ...form, description: event.target.value })}
                placeholder="Misalnya: staf gudang"
                className="field w-full"
                autoComplete="off"
              />
            </label>

            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                {form.id === null ? "Kata sandi" : "Kata sandi baru"}
              </span>
              <input
                type="password"
                value={form.password}
                onChange={(event) => setForm({ ...form, password: event.target.value })}
                placeholder={form.id === null ? "Minimal 6 karakter" : "Kosongkan bila tetap"}
                className="field w-full"
                autoComplete="new-password"
              />
            </label>

            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">Peran</span>
              <select
                value={form.role}
                onChange={(event) => setForm({ ...form, role: event.target.value })}
                className="field w-full"
              >
                <option value="">Pilih peran</option>
                {data.roles.map((role) => (
                  <option key={role.id} value={role.id}>
                    {role.name}
                  </option>
                ))}
              </select>
            </label>

            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                Panjang jawaban maksimal
              </span>
              <input
                value={form.maxTokens}
                onChange={(event) => setForm({ ...form, maxTokens: event.target.value })}
                className="field w-full"
                inputMode="numeric"
              />
            </label>

            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                Ditambahkan oleh
              </span>
              <select
                value={form.addedBy}
                onChange={(event) => setForm({ ...form, addedBy: event.target.value })}
                className="field w-full"
              >
                <option value="">Tidak ditentukan</option>
                {data.admins.map((admin) => (
                  <option key={admin.id} value={admin.id}>
                    {admin.name}
                  </option>
                ))}
              </select>
            </label>
          </div>

          <div className="mt-4 border-t border-line/70 pt-3">
            <Check
              checked={form.isAdmin}
              onChange={(value) => setForm({ ...form, isAdmin: value, isSuperAdmin: false })}
              label="Admin"
              hint="Bisa membuka halaman pengaturan dan mengelola pengguna."
            />
            <Check
              checked={form.isSuperAdmin}
              onChange={(value) => setForm({ ...form, isSuperAdmin: value, isAdmin: false })}
              label="Admin utama"
              hint="Akses penuh, termasuk mengelola admin lain."
            />
            <Check
              checked={form.scopeLimited}
              onChange={(value) => setForm({ ...form, scopeLimited: value })}
              label="Batasi pada data yang diizinkan"
              hint="Jawaban hanya memakai tabel yang diberikan pada peran."
            />
          </div>

          {data.models.length > 0 && (
            <div className="mt-4 border-t border-line/70 pt-3">
              <h3 className="text-[0.8125rem] font-semibold text-ink">Model AI</h3>
              <p className="mt-0.5 text-[0.75rem] text-faint">
                Model yang boleh dipakai pengguna ini.
              </p>
              <div className="mt-2 grid gap-x-4 sm:grid-cols-2">
                {data.models.map((model) => (
                  <Check
                    key={model.id}
                    checked={form.aiModels.includes(model.id)}
                    onChange={(value) =>
                      setForm({
                        ...form,
                        aiModels: value
                          ? [...form.aiModels, model.id]
                          : form.aiModels.filter((id) => id !== model.id),
                      })
                    }
                    label={model.display_name || model.model_name}
                    hint={model.provider}
                  />
                ))}
              </div>
            </div>
          )}

          {data.keys.length > 0 && (
            <div className="mt-4 border-t border-line/70 pt-3">
              <h3 className="text-[0.8125rem] font-semibold text-ink">Kunci API</h3>
              <p className="mt-0.5 text-[0.75rem] text-faint">
                Kunci yang dipakai untuk model di atas.
              </p>
              <div className="mt-2 grid gap-x-4 sm:grid-cols-2">
                {data.keys.map((key) => (
                  <Check
                    key={key.id}
                    checked={form.aiKeys.includes(key.id)}
                    onChange={(value) =>
                      setForm({
                        ...form,
                        aiKeys: value
                          ? [...form.aiKeys, key.id]
                          : form.aiKeys.filter((id) => id !== key.id),
                      })
                    }
                    label={key.key_name}
                    hint={`${key.provider}${key.limit_reached ? " · batas tercapai" : ""}`}
                  />
                ))}
              </div>
            </div>
          )}

          {!form.isAdmin && !form.isSuperAdmin && data.admins.length > 0 && (
            <div className="mt-4 border-t border-line/70 pt-3">
              <h3 className="text-[0.8125rem] font-semibold text-ink">Dikelola oleh</h3>
              <p className="mt-0.5 text-[0.75rem] text-faint">
                Admin yang bisa mengubah akun ini.
              </p>
              <div className="mt-2 grid gap-x-4 sm:grid-cols-2">
                {data.admins.map((admin) => (
                  <Check
                    key={admin.id}
                    checked={form.managers.includes(admin.id)}
                    onChange={(value) =>
                      setForm({
                        ...form,
                        managers: value
                          ? [...form.managers, admin.id]
                          : form.managers.filter((id) => id !== admin.id),
                      })
                    }
                    label={admin.name}
                  />
                ))}
              </div>
            </div>
          )}

          <div className="mt-5 flex flex-wrap items-center gap-2">
            <button
              type="button"
              onClick={() => save.mutate(form)}
              disabled={save.isPending}
              className="btn-primary disabled:opacity-50"
            >
              {save.isPending ? "Menyimpan…" : "Simpan"}
            </button>
            <button type="button" onClick={() => setForm(null)} className="btn-quiet">
              Batal
            </button>

            {form.id !== null && (
              <div className="ml-auto flex flex-wrap gap-2">
                <button
                  type="button"
                  onClick={() => makeToken.mutate(form.id as number)}
                  disabled={makeToken.isPending}
                  className="btn-quiet"
                >
                  Buat token akses
                </button>
                {data.items.find((item) => item.id === form.id)?.has_mcp_token && (
                  <button
                    type="button"
                    onClick={() => dropToken.mutate(form.id as number)}
                    disabled={dropToken.isPending}
                    className="btn-quiet text-danger"
                  >
                    Cabut token
                  </button>
                )}
                <button
                  type="button"
                  onClick={() => {
                    if (window.confirm(`Hapus ${form.name}? Tindakan ini tidak bisa dibatalkan.`)) {
                      remove.mutate(form.id as number);
                    }
                  }}
                  disabled={remove.isPending}
                  className="btn-quiet text-danger"
                >
                  Hapus
                </button>
              </div>
            )}
          </div>
        </section>
      )}
    </div>
  );
}
