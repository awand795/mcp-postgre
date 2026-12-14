import { useState } from "react";
import { useQuery } from "@tanstack/react-query";
import { api } from "../lib/api";
import { formatDate } from "../lib/format";
import type {
  AdminDatabase,
  AdminModel,
  AdminRole,
  AdminStats,
  AdminUser,
} from "../lib/types";
import { useAuth } from "../lib/auth";

type Tab = "ringkasan" | "pengguna" | "peran" | "basis-data" | "model";

const TABS: { id: Tab; label: string }[] = [
  { id: "ringkasan", label: "Ringkasan" },
  { id: "pengguna", label: "Pengguna" },
  { id: "peran", label: "Peran" },
  { id: "basis-data", label: "Basis data" },
  { id: "model", label: "Model AI" },
];

function Row({ label, value }: { label: string; value: string | number }) {
  return (
    <div className="flex items-baseline justify-between gap-4 border-b border-mist-deep/70 py-2 last:border-0">
      <dt className="text-[13px] text-neutral-600">{label}</dt>
      <dd className="font-mono text-[13px] text-ink">{value}</dd>
    </div>
  );
}

function Panel({ title, children }: { title: string; children: React.ReactNode }) {
  return (
    <section className="sheet p-5">
      <h2 className="eyebrow">{title}</h2>
      <div className="mt-3">{children}</div>
    </section>
  );
}

export function AdminPage() {
  const { user } = useAuth();
  const [tab, setTab] = useState<Tab>("ringkasan");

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
    <div className="flex min-h-0 flex-1 flex-col bg-mist">
      <div className="border-b border-mist-deep bg-white px-4 sm:px-8">
        <div className="flex items-baseline gap-3 pt-5">
          <h1 className="font-display text-xl font-600 tracking-tight">Ruang kendali</h1>
          <span className="font-mono text-[10px] tracking-[0.14em] text-neutral-500 uppercase">
            {user?.is_super_admin ? "super admin" : "admin"}
          </span>
        </div>

        <nav className="mt-4 flex gap-1 overflow-x-auto" aria-label="Bagian admin">
          {TABS.map((item) => (
            <button
              key={item.id}
              type="button"
              onClick={() => setTab(item.id)}
              aria-current={tab === item.id ? "page" : undefined}
              className={`-mb-px shrink-0 border-b-2 px-3 py-2 font-mono text-[11px] tracking-wide uppercase transition-colors ${
                tab === item.id
                  ? "border-brass text-ink"
                  : "border-transparent text-neutral-500 hover:text-ink"
              }`}
            >
              {item.label}
            </button>
          ))}
        </nav>
      </div>

      <div className="scroll-thin flex-1 overflow-y-auto px-4 py-6 sm:px-8">
        <div className="mx-auto grid max-w-4xl gap-4">
          {tab === "ringkasan" && (
            <>
              {stats.isLoading && <p className="font-mono text-[11px] text-neutral-500">memuat…</p>}
              {stats.isError && (
                <p className="text-[13px] text-signal">{(stats.error as Error).message}</p>
              )}
              {stats.data && (
                <div className="grid gap-4 sm:grid-cols-2">
                  <Panel title="aktivitas">
                    <dl>
                      <Row label="Pengguna terdaftar" value={stats.data.users} />
                      <Row label="Sesi obrolan" value={stats.data.sessions} />
                      <Row label="Pesan tersimpan" value={stats.data.messages} />
                    </dl>
                  </Panel>
                  <Panel title="sumber daya">
                    <dl>
                      <Row label="Koneksi basis data" value={stats.data.databases} />
                      <Row label="Model AI terdaftar" value={stats.data.ai_models} />
                    </dl>
                  </Panel>
                </div>
              )}
            </>
          )}

          {tab === "pengguna" && (
            <Panel title="daftar pengguna">
              {users.isLoading && <p className="text-[13px] text-neutral-500">memuat…</p>}
              {users.data && (
                <div className="scroll-thin overflow-x-auto">
                  <table className="w-full border-collapse text-[13px]">
                    <thead>
                      <tr className="border-b border-mist-deep">
                        <th className="py-2 pr-3 text-left font-500 text-neutral-600">Nama</th>
                        <th className="py-2 pr-3 text-left font-500 text-neutral-600">Email</th>
                        <th className="py-2 pr-3 text-left font-500 text-neutral-600">Peran</th>
                        <th className="py-2 text-left font-500 text-neutral-600">Dibuat</th>
                      </tr>
                    </thead>
                    <tbody>
                      {users.data.map((item) => (
                        <tr key={item.id} className="border-b border-mist-deep/60 last:border-0">
                          <td className="py-2 pr-3">
                            <span className="text-ink">{item.name}</span>
                            {item.is_super_admin && (
                              <span className="stamp stamp-done ml-2">super</span>
                            )}
                          </td>
                          <td className="py-2 pr-3 font-mono text-[12px] text-neutral-600">
                            {item.email}
                          </td>
                          <td className="py-2 pr-3 text-neutral-700">{item.role ?? "—"}</td>
                          <td className="py-2 font-mono text-[12px] text-neutral-500">
                            {formatDate(item.created_at)}
                          </td>
                        </tr>
                      ))}
                    </tbody>
                  </table>
                </div>
              )}
            </Panel>
          )}

          {tab === "peran" && (
            <Panel title="peran dan izin">
              {roles.data && (
                <ul className="space-y-2">
                  {roles.data.map((role) => (
                    <li key={role.id} className="border-b border-mist-deep/70 pb-2 last:border-0">
                      <p className="text-[13px] font-500 text-ink">{role.name}</p>
                      <p className="mt-0.5 text-[12.5px] text-neutral-600">
                        {role.description ?? "Tanpa deskripsi."}
                      </p>
                    </li>
                  ))}
                </ul>
              )}
              {roles.data?.length === 0 && (
                <p className="text-[13px] text-neutral-500">Belum ada peran terdaftar.</p>
              )}
            </Panel>
          )}

          {tab === "basis-data" && (
            <Panel title="koneksi basis data">
              {databases.data && (
                <ul className="space-y-3">
                  {databases.data.map((db) => (
                    <li key={db.id} className="border-b border-mist-deep/70 pb-3 last:border-0">
                      <div className="flex flex-wrap items-baseline gap-2">
                        <span className="text-[13px] font-500 text-ink">{db.name}</span>
                        <span className="stamp text-steel">{db.driver}</span>
                        {db.is_default && <span className="stamp stamp-done">default</span>}
                        {!db.is_active && <span className="stamp stamp-error">nonaktif</span>}
                      </div>
                      <p className="mt-1 font-mono text-[11.5px] text-neutral-600">
                        {db.host ?? "tunnel"} · {db.database}
                      </p>
                    </li>
                  ))}
                </ul>
              )}
              {databases.data?.length === 0 && (
                <p className="text-[13px] text-neutral-500">Belum ada koneksi terdaftar.</p>
              )}
              <p className="mt-3 font-mono text-[10.5px] leading-relaxed text-neutral-500">
                Kredensial tidak pernah dikirim ke peramban. Pengelolaan password dilakukan
                langsung di server.
              </p>
            </Panel>
          )}

          {tab === "model" && (
            <Panel title="model ai">
              {models.data && (
                <ul className="space-y-2">
                  {models.data.map((model) => (
                    <li
                      key={model.id}
                      className="flex flex-wrap items-baseline gap-2 border-b border-mist-deep/70 pb-2 last:border-0"
                    >
                      <span className="text-[13px] text-ink">
                        {model.display_name || model.model_name}
                      </span>
                      <span className="font-mono text-[11px] text-neutral-500">
                        {model.model_name}
                      </span>
                      <span className="stamp text-steel">{model.provider}</span>
                      {model.is_active ? (
                        <span className="stamp stamp-done">aktif</span>
                      ) : (
                        <span className="stamp text-neutral-500">nonaktif</span>
                      )}
                    </li>
                  ))}
                </ul>
              )}
              {models.data?.length === 0 && (
                <p className="text-[13px] text-neutral-500">
                  Belum ada model terdaftar. Chatbot memerlukan minimal satu model aktif.
                </p>
              )}
            </Panel>
          )}
        </div>
      </div>
    </div>
  );
}
