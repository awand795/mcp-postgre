import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { formatDate } from "../lib/format";
import type {
  AdminDatabase,
  AdminModel,
  AdminRole,
  AdminStats,
  AdminUser,
  TestConnectionResult,
} from "../lib/types";
import { useAuth } from "../lib/auth";
import { BrandMark } from "../components/BrandMark";

type Tab = "ringkasan" | "pengguna" | "peran" | "basis-data" | "model";

const TABS: { id: Tab; label: string }[] = [
  { id: "ringkasan", label: "Ringkasan" },
  { id: "pengguna", label: "Pengguna" },
  { id: "peran", label: "Peran" },
  { id: "basis-data", label: "Sumber data" },
  { id: "model", label: "Model AI" },
];

function Row({ label, value }: { label: string; value: string | number }) {
  return (
    <div className="flex items-baseline justify-between gap-4 border-b border-line/70 py-2 last:border-0">
      <dt className="text-[0.8125rem] text-muted">{label}</dt>
      <dd className="text-[0.875rem] font-semibold text-ink">{value}</dd>
    </div>
  );
}

function Panel({
  title,
  description,
  children,
}: {
  title: string;
  description?: string;
  children: React.ReactNode;
}) {
  return (
    <section className="sheet p-5">
      <h2 className="text-[0.9375rem] font-semibold text-ink">{title}</h2>
      {description && <p className="mt-1 text-[0.8125rem] text-muted">{description}</p>}
      <div className="mt-3">{children}</div>
    </section>
  );
}

export function AdminPage({ onBack }: { onBack: () => void }) {
  const { user } = useAuth();
  const [tab, setTab] = useState<Tab>("ringkasan");
  const queryClient = useQueryClient();
  const [probes, setProbes] = useState<Record<number, TestConnectionResult>>({});

  const testConnection = useMutation({
    mutationFn: (id: number) =>
      api<TestConnectionResult>(`/admin/databases/${id}/test`, { method: "POST" }),
    onSuccess: (result, id) => {
      setProbes((prev) => ({ ...prev, [id]: result }));
      queryClient.invalidateQueries({ queryKey: ["admin", "databases"] });
    },
  });

  const stats = useQuery({
    queryKey: ["admin", "stats"],
    queryFn: () => api<AdminStats>("/admin/stats"),
    enabled: tab === "ringkasan",
  });

  const users = useQuery({
    queryKey: ["admin", "users"],
    queryFn: () => api<AdminUser[]>("/admin/users"),
    enabled: tab === "pengguna",
  });

  const roles = useQuery({
    queryKey: ["admin", "roles"],
    queryFn: () => api<AdminRole[]>("/admin/roles"),
    enabled: tab === "peran",
  });

  const databases = useQuery({
    queryKey: ["admin", "databases"],
    queryFn: () => api<AdminDatabase[]>("/admin/databases"),
    enabled: tab === "basis-data",
  });

  const models = useQuery({
    queryKey: ["admin", "models"],
    queryFn: () => api<AdminModel[]>("/admin/models"),
    enabled: tab === "model",
  });

  return (
    <div className="flex min-h-0 flex-1 flex-col bg-canvas">
      <header className="border-b border-line bg-surface px-4 pt-3 sm:px-8">
        <div className="mx-auto max-w-4xl">
          <div className="flex items-center gap-2">
            <button type="button" onClick={onBack} className="btn-quiet -ml-1.5">
              <svg viewBox="0 0 16 16" fill="none" className="h-4 w-4" aria-hidden="true">
                <path
                  d="M9.5 4 5.5 8l4 4"
                  stroke="currentColor"
                  strokeWidth="1.6"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
              Kembali
            </button>
            <span className="ml-auto chip">
              {user?.is_super_admin ? "Admin utama" : "Admin"}
            </span>
          </div>

          <h1 className="mt-1 flex items-center gap-2 text-[1.375rem] font-semibold tracking-tight text-ink">
            <BrandMark className="h-6 w-6" />
            Pengaturan
          </h1>

          <nav className="mt-3 flex gap-1 overflow-x-auto" aria-label="Bagian pengaturan">
            {TABS.map((item) => (
              <button
                key={item.id}
                type="button"
                onClick={() => setTab(item.id)}
                aria-current={tab === item.id ? "page" : undefined}
                className={`-mb-px shrink-0 border-b-2 px-3 py-2 text-[0.8125rem] font-medium transition-colors ${
                  tab === item.id
                    ? "border-accent text-ink"
                    : "border-transparent text-muted hover:text-ink"
                }`}
              >
                {item.label}
              </button>
            ))}
          </nav>
        </div>
      </header>

      <div className="scroll-thin flex-1 overflow-y-auto px-4 py-6 sm:px-8">
        <div className="mx-auto grid max-w-4xl gap-4">
          {tab === "ringkasan" && (
            <>
              {stats.isLoading && <p className="text-[0.875rem] text-faint">Memuat…</p>}
              {stats.isError && (
                <p className="text-[0.875rem] text-danger">{(stats.error as Error).message}</p>
              )}
              {stats.data && (
                <div className="grid gap-4 sm:grid-cols-2">
                  <Panel title="Aktivitas">
                    <dl>
                      <Row label="Pengguna terdaftar" value={stats.data.users} />
                      <Row label="Percakapan" value={stats.data.sessions} />
                      <Row label="Pesan tersimpan" value={stats.data.messages} />
                    </dl>
                  </Panel>
                  <Panel title="Sumber daya">
                    <dl>
                      <Row label="Sumber data" value={stats.data.databases} />
                      <Row label="Model AI" value={stats.data.ai_models} />
                    </dl>
                  </Panel>
                </div>
              )}
            </>
          )}

          {tab === "pengguna" && (
            <Panel title="Daftar pengguna" description="Siapa saja yang bisa memakai darkotech AI.">
              {users.isLoading && <p className="text-[0.875rem] text-muted">Memuat…</p>}
              {users.data && (
                <div className="scroll-thin overflow-x-auto">
                  <table className="w-full border-collapse text-[0.875rem]">
                    <thead>
                      <tr className="border-b border-line">
                        <th className="py-2 pr-3 text-left font-semibold text-muted">Nama</th>
                        <th className="py-2 pr-3 text-left font-semibold text-muted">Email</th>
                        <th className="py-2 pr-3 text-left font-semibold text-muted">Peran</th>
                        <th className="py-2 text-left font-semibold text-muted">Bergabung</th>
                      </tr>
                    </thead>
                    <tbody>
                      {users.data.map((item) => (
                        <tr key={item.id} className="border-b border-line/60 last:border-0">
                          <td className="py-2 pr-3">
                            <span className="text-ink">{item.name}</span>
                            {item.is_super_admin && (
                              <span className="chip chip-accent ml-2">Admin utama</span>
                            )}
                          </td>
                          <td className="py-2 pr-3 text-muted">{item.email}</td>
                          <td className="py-2 pr-3 text-ink-soft">{item.role ?? "—"}</td>
                          <td className="py-2 text-muted">{formatDate(item.created_at)}</td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </Panel>
          )}

          {tab === "peran" && (
            <Panel title="Peran dan akses" description="Peran menentukan data apa yang boleh dilihat.">
              {roles.data && (
                <ul className="space-y-2">
                  {roles.data.map((role) => (
                    <li key={role.id} className="border-b border-line/70 pb-2 last:border-0">
                      <p className="text-[0.875rem] font-semibold text-ink">{role.name}</p>
                      <p className="mt-0.5 text-[0.8125rem] text-muted">
                        {role.description ?? "Tanpa keterangan."}
                      </p>
                    </li>
                  ))}
                </ul>
              )}
              {roles.data?.length === 0 && (
                <p className="text-[0.875rem] text-muted">Belum ada peran.</p>
              )}
            </Panel>
          )}

          {tab === "basis-data" && (
            <Panel
              title="Sumber data"
              description="Tempat darkotech AI mengambil angka untuk menjawab pertanyaan."
            >
              {databases.data && (
                <ul className="space-y-3">
                  {databases.data.map((db) => {
                    const probe = probes[db.id];
                    const busy =
                      testConnection.isPending && testConnection.variables === db.id;
                    const status = probe?.ok ?? db.test_status === "success";

                    return (
                      <li key={db.id} className="border-b border-line/70 pb-3 last:border-0">
                        <div className="flex flex-wrap items-center gap-2">
                          <span className="text-[0.875rem] font-semibold text-ink">{db.name}</span>
                          {db.is_default && <span className="chip chip-accent">Utama</span>}
                          {!db.is_active && <span className="chip chip-danger">Nonaktif</span>}
                          {!db.driver_supported && <span className="chip">Belum didukung</span>}
                        </div>

                        <p className="mt-1 text-[0.8125rem] text-muted">
                          {[db.driver_label ?? db.driver, db.host ?? "berkas lokal", db.database]
                            .filter((part) => part.trim().length > 0)
                            .join(" · ")}
                        </p>

                        <div className="mt-2 flex flex-wrap items-center gap-2">
                          <button
                            type="button"
                            onClick={() => testConnection.mutate(db.id)}
                            disabled={busy}
                            className="btn-quiet"
                          >
                            {busy ? "Memeriksa…" : "Periksa koneksi"}
                          </button>
                          {probe && (
                            <span
                              className={`chip ${probe.ok ? "chip-accent" : "chip-danger"}`}
                            >
                              {probe.ok
                                ? `Terhubung · ${probe.table_count ?? 0} tabel`
                                : "Gagal terhubung"}
                            </span>
                          )}
                          {!probe && status && <span className="chip chip-accent">Terhubung</span>}
                        </div>

                        {probe && !probe.ok && (
                          <p className="mt-1 text-[0.8125rem] text-danger">{probe.message}</p>
                        )}
                      </li>
                    );
                  })}
                </ul>
              )}
              {testConnection.isError && (
                <p className="mt-2 text-[0.8125rem] text-danger">
                  {(testConnection.error as Error).message}
                </p>
              )}
              {databases.data?.length === 0 && (
                <p className="text-[0.875rem] text-muted">Belum ada sumber data.</p>
              )}
              <p className="mt-3 text-[0.75rem] leading-relaxed text-faint">
                Kata sandi sumber data tidak pernah dikirim ke peramban.
              </p>
            </Panel>
          )}

          {tab === "model" && (
            <Panel title="Model AI" description="Mesin yang menyusun jawaban.">
              {models.data && (
                <ul className="space-y-2">
                  {models.data.map((model) => (
                    <li
                      key={model.id}
                      className="flex flex-wrap items-center gap-2 border-b border-line/70 pb-2 last:border-0"
                    >
                      <span className="text-[0.875rem] text-ink">
                        {model.display_name || model.model_name}
                      </span>
                      <span className="text-[0.75rem] text-faint">{model.provider}</span>
                      {model.is_active ? (
                        <span className="chip chip-accent">Aktif</span>
                      ) : (
                        <span className="chip">Nonaktif</span>
                      )}
                    </li>
                  ))}
                </ul>
              )}
              {models.data?.length === 0 && (
                <p className="text-[0.875rem] text-muted">
                  Belum ada model. darkotech AI butuh minimal satu model aktif.
                </p>
              )}
            </Panel>
          )}
        </div>
      </div>
    </div>
  );
}
