import { useState, type FormEvent } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import type {
  AdminDatabase,
  DatabaseTestAllResult,
  TestConnectionResult,
} from "../lib/types";
import { useToast } from "../components/ToastProvider";

const DRIVERS = [
  { value: "pgsql", label: "PostgreSQL" },
  { value: "mysql", label: "MySQL" },
  { value: "mariadb", label: "MariaDB" },
  { value: "sqlsrv", label: "SQL Server" },
  { value: "sqlite", label: "SQLite" },
  { value: "clickhouse", label: "ClickHouse" },
];

interface FormState {
  id: number | null;
  name: string;
  code: string;
  driver: string;
  host: string;
  port: string;
  database: string;
  username: string;
  password: string;
  schema: string;
  table_filters: string;
  ssl_mode: string;
  connection_timeout: string;
  description: string;
  is_active: boolean;
  is_default: boolean;
  use_ssh: boolean;
  ssh_host: string;
  ssh_port: string;
  ssh_username: string;
  ssh_auth_type: string;
  ssh_password: string;
  ssh_private_key: string;
}

const EMPTY: FormState = {
  id: null,
  name: "",
  code: "",
  driver: "pgsql",
  host: "",
  port: "",
  database: "",
  username: "",
  password: "",
  schema: "",
  table_filters: "",
  ssl_mode: "",
  connection_timeout: "30",
  description: "",
  is_active: true,
  is_default: false,
  use_ssh: false,
  ssh_host: "",
  ssh_port: "22",
  ssh_username: "",
  ssh_auth_type: "password",
  ssh_password: "",
  ssh_private_key: "",
};

function fromDatabase(db: AdminDatabase): FormState {
  return {
    id: db.id,
    name: db.name,
    code: db.code,
    driver: db.driver,
    host: db.host ?? "",
    port: "",
    database: db.database,
    username: db.username ?? "",
    password: "",
    schema: db.schema ?? "",
    table_filters: db.table_filters ?? "",
    ssl_mode: db.ssl_mode ?? "",
    connection_timeout: String(db.connection_timeout ?? 30),
    description: db.description ?? "",
    is_active: db.is_active,
    is_default: db.is_default,
    use_ssh: db.use_ssh,
    ssh_host: db.ssh_host ?? "",
    ssh_port: String(db.ssh_port ?? 22),
    ssh_username: db.ssh_username ?? "",
    ssh_auth_type: db.ssh_auth_type ?? "password",
    ssh_password: "",
    ssh_private_key: "",
  };
}

function toPayload(form: FormState) {
  const port = Number(form.port);
  const timeout = Number(form.connection_timeout);
  const sshPort = Number(form.ssh_port);
  const payload: Record<string, unknown> = {
    name: form.name.trim(),
    code: form.code.trim(),
    driver: form.driver,
    host: form.host.trim(),
    database: form.database.trim(),
    username: form.username.trim(),
    schema: form.schema.trim(),
    table_filters: form.table_filters,
    ssl_mode: form.ssl_mode.trim() || null,
    connection_timeout: Number.isFinite(timeout) && timeout > 0 ? timeout : 30,
    description: form.description.trim(),
    is_active: form.is_active,
    is_default: form.is_default,
    use_ssh: form.use_ssh,
    ssh_host: form.ssh_host.trim(),
    ssh_port: Number.isFinite(sshPort) && sshPort > 0 ? sshPort : 22,
    ssh_username: form.ssh_username.trim(),
    ssh_auth_type: form.ssh_auth_type,
  };
  if (Number.isFinite(port) && port > 0) payload.port = port;
  if (form.password) payload.password = form.password;
  if (form.ssh_password) payload.ssh_password = form.ssh_password;
  if (form.ssh_private_key.trim()) payload.ssh_private_key = form.ssh_private_key;
  return payload;
}

function Labeled({
  label,
  htmlFor,
  hint,
  children,
}: {
  label: string;
  htmlFor?: string;
  hint?: string;
  children: React.ReactNode;
}) {
  return (
    <div>
      <label htmlFor={htmlFor} className="mb-1.5 block text-[0.8125rem] font-medium text-ink-soft">
        {label}
      </label>
      {children}
      {hint && <p className="mt-1 text-[0.75rem] leading-snug text-faint">{hint}</p>}
    </div>
  );
}

function Check({
  checked,
  onChange,
  label,
}: {
  checked: boolean;
  onChange: (value: boolean) => void;
  label: string;
}) {
  return (
    <label className="flex items-center gap-2 text-[0.875rem] text-ink-soft">
      <input
        type="checkbox"
        checked={checked}
        onChange={(event) => onChange(event.target.checked)}
        className="h-4 w-4 accent-accent"
      />
      {label}
    </label>
  );
}

export function DatabasePanel() {
  const toast = useToast();
  const queryClient = useQueryClient();
  const [form, setForm] = useState<FormState | null>(null);
  const [schemas, setSchemas] = useState<string[]>([]);
  const [testResult, setTestResult] = useState<TestConnectionResult | null>(null);
  const [formError, setFormError] = useState<string | null>(null);
  const [testAll, setTestAll] = useState<DatabaseTestAllResult | null>(null);

  const databases = useQuery({
    queryKey: ["admin", "databases"],
    queryFn: () => api<AdminDatabase[]>("/admin/databases"),
  });

  const refresh = () => {
    queryClient.invalidateQueries({ queryKey: ["admin", "databases"] });
    queryClient.invalidateQueries({ queryKey: ["admin", "stats"] });
  };

  const save = useMutation({
    mutationFn: (current: FormState) => {
      const payload = toPayload(current);
      return current.id
        ? api<{ message?: string }>(`/admin/databases/${current.id}`, {
            method: "PUT",
            body: JSON.stringify(payload),
          })
        : api<{ message?: string }>("/admin/databases", {
            method: "POST",
            body: JSON.stringify(payload),
          });
    },
    onSuccess: (result) => {
      toast.push(result.message ?? "Sumber data tersimpan.");
      setForm(null);
      setFormError(null);
      setTestResult(null);
      setSchemas([]);
      refresh();
    },
    onError: (error: Error) => setFormError(error.message),
  });

  const remove = useMutation({
    mutationFn: (id: number) =>
      api<{ message?: string }>(`/admin/databases/${id}`, { method: "DELETE" }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Sumber data dihapus.");
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const probe = useMutation({
    mutationFn: (id: number) =>
      api<TestConnectionResult>(`/admin/databases/${id}/test`, { method: "POST" }),
    onSuccess: (result, id) => {
      if (form && form.id === id) setTestResult(result);
      toast.push(
        result.ok ? result.message : result.message || "Koneksi gagal.",
        result.ok ? undefined : "error",
      );
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const probeForm = useMutation({
    mutationFn: (current: FormState) =>
      api<Record<string, unknown>>("/admin/databases/load-schemas", {
        method: "POST",
        body: JSON.stringify({ ...toPayload(current), test_only: true }),
      }),
    onSuccess: (result) => {
      const ok = Boolean(result.success ?? result.ok);
      const message =
        typeof result.message === "string" ? result.message : ok ? "Koneksi berhasil." : "Koneksi gagal.";
      if (ok) {
        setTestResult({
          ok: true,
          driver: form?.driver ?? "",
          version: typeof result.version === "string" ? result.version : null,
          table_count: typeof result.table_count === "number" ? result.table_count : null,
          message,
        });
      } else {
        const error = typeof result.error === "string" ? result.error : message;
        setTestResult({ ok: false, driver: form?.driver ?? "", version: null, table_count: null, message: error });
      }
    },
    onError: (error: Error) =>
      setTestResult({ ok: false, driver: form?.driver ?? "", version: null, table_count: null, message: error.message }),
  });

  const loadSchemas = useMutation({
    mutationFn: (current: FormState) =>
      api<{ schemas?: string[]; success?: boolean; error?: string }>("/admin/databases/load-schemas", {
        method: "POST",
        body: JSON.stringify(toPayload(current)),
      }),
    onSuccess: (result) => {
      if (result.success === false) {
        setFormError(result.error ?? "Gagal mengambil daftar schema.");
        return;
      }
      setFormError(null);
      setSchemas(result.schemas ?? []);
      if ((result.schemas ?? []).length === 0) {
        toast.push("Tidak ada schema yang ditemukan.", "error");
      } else {
        toast.push(`${result.schemas!.length} schema ditemukan.`);
      }
    },
    onError: (error: Error) => setFormError(error.message),
  });

  const testAllMutation = useMutation({
    mutationFn: () => api<DatabaseTestAllResult>("/admin/databases/test-all"),
    onSuccess: (result) => {
      setTestAll(result);
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const clearCache = useMutation({
    mutationFn: () => api<{ message?: string }>("/admin/cache/clear", { method: "POST" }),
    onSuccess: (result) => toast.push(result.message ?? "Cache dibersihkan."),
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const update = <K extends keyof FormState>(key: K, value: FormState[K]) =>
    setForm((prev) => (prev ? { ...prev, [key]: value } : prev));

  function submit(event: FormEvent) {
    event.preventDefault();
    if (!form || save.isPending) return;
    setFormError(null);
    save.mutate(form);
  }

  const list = databases.data ?? [];

  return (
    <div className="grid gap-4">
      <section className="sheet p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-[0.9375rem] font-semibold text-ink">Sumber data</h2>
            <p className="mt-1 text-[0.8125rem] text-muted">
              Tempat darkotech AI mengambil angka untuk menjawab pertanyaan.
            </p>
          </div>
          <div className="flex flex-wrap gap-2">
            <button
              type="button"
              onClick={() => testAllMutation.mutate()}
              disabled={testAllMutation.isPending}
              className="btn-quiet disabled:opacity-50"
            >
              {testAllMutation.isPending ? "Memeriksa…" : "Periksa semua"}
            </button>
            <button
              type="button"
              onClick={() => clearCache.mutate()}
              disabled={clearCache.isPending}
              className="btn-quiet disabled:opacity-50"
            >
              {clearCache.isPending ? "Membersihkan…" : "Bersihkan cache"}
            </button>
            <button
              type="button"
              onClick={() => {
                setForm({ ...EMPTY });
                setSchemas([]);
                setTestResult(null);
                setFormError(null);
              }}
              className="btn-primary"
            >
              Tambah sumber data
            </button>
          </div>
        </div>

        {testAll && (
          <div className="mt-4 rounded-xl border border-line bg-canvas p-3">
            <p className="text-[0.875rem] font-medium text-ink">
              {testAll.healthy} dari {testAll.total} sumber data sehat
              {testAll.unhealthy > 0 && ` · ${testAll.unhealthy} bermasalah`}
            </p>
            {testAll.unhealthy > 0 && (
              <ul className="mt-2 space-y-1 text-[0.8125rem] text-danger">
                {testAll.databases
                  .filter((item) => !item.success)
                  .map((item) => (
                    <li key={item.id}>
                      {item.name}: {item.error ?? "Tidak bisa terhubung."}
                    </li>
                  ))}
              </ul>
            )}
          </div>
        )}

        {databases.isLoading && <p className="mt-4 text-[0.875rem] text-faint">Memuat…</p>}
        {databases.isError && (
          <p className="mt-4 text-[0.875rem] text-danger">{(databases.error as Error).message}</p>
        )}

        {list.length > 0 && (
          <ul className="mt-4 grid gap-3">
            {list.map((db) => (
              <li key={db.id} className="rounded-xl border border-line bg-canvas/60 p-4">
                <div className="flex flex-wrap items-start justify-between gap-3">
                  <div className="min-w-0">
                    <div className="flex flex-wrap items-center gap-2">
                      <span className="text-[0.9375rem] font-semibold text-ink">{db.name}</span>
                      {db.is_default && <span className="chip chip-accent">Utama</span>}
                      {!db.is_active && <span className="chip chip-danger">Nonaktif</span>}
                      {!db.driver_supported && <span className="chip">Belum didukung</span>}
                      {db.use_ssh && <span className="chip">SSH</span>}
                    </div>
                    <p className="mt-1 text-[0.8125rem] text-muted">
                      {[db.driver_label ?? db.driver, db.host ?? "berkas lokal", db.database]
                        .filter((part) => part.trim().length > 0)
                        .join(" · ")}
                    </p>
                    {db.description && (
                      <p className="mt-1 text-[0.8125rem] text-ink-soft">{db.description}</p>
                    )}
                  </div>
                  <div className="flex flex-wrap gap-2">
                    <button
                      type="button"
                      onClick={() => probe.mutate(db.id)}
                      disabled={probe.isPending && probe.variables === db.id}
                      className="btn-quiet disabled:opacity-50"
                    >
                      {probe.isPending && probe.variables === db.id ? "Memeriksa…" : "Periksa"}
                    </button>
                    <button
                      type="button"
                      onClick={() => {
                        setForm(fromDatabase(db));
                        setSchemas([]);
                        setTestResult(null);
                        setFormError(null);
                      }}
                      className="btn-quiet"
                    >
                      Ubah
                    </button>
                    <button
                      type="button"
                      onClick={() => remove.mutate(db.id)}
                      disabled={remove.isPending}
                      className="btn-quiet text-danger disabled:opacity-50"
                    >
                      Hapus
                    </button>
                  </div>
                </div>
              </li>
            ))}
          </ul>
        )}
        {databases.data && list.length === 0 && (
          <p className="mt-4 text-[0.875rem] text-muted">Belum ada sumber data.</p>
        )}
        <p className="mt-4 text-[0.75rem] leading-relaxed text-faint">
          Kata sandi sumber data tidak pernah dikirim ke peramban.
        </p>
      </section>

      {form && (
        <form onSubmit={submit} className="sheet p-5">
          <div className="flex flex-wrap items-center justify-between gap-2">
            <h2 className="text-[0.9375rem] font-semibold text-ink">
              {form.id ? `Ubah sumber data: ${form.name || "tanpa nama"}` : "Sumber data baru"}
            </h2>
            <button
              type="button"
              onClick={() => {
                setForm(null);
                setFormError(null);
              }}
              className="btn-quiet"
            >
              Tutup
            </button>
          </div>

          <div className="mt-4 grid gap-4 sm:grid-cols-2">
            <Labeled label="Nama" htmlFor="db-name">
              <input
                id="db-name"
                required
                value={form.name}
                onChange={(event) => update("name", event.target.value)}
                className="field"
                placeholder="Contoh: Basis data penjualan"
              />
            </Labeled>
            <Labeled label="Kode" htmlFor="db-code" hint="Huruf kecil, tanpa spasi. Dipakai untuk izin peran.">
              <input
                id="db-code"
                value={form.code}
                onChange={(event) => update("code", event.target.value)}
                className="field"
                placeholder="penjualan"
              />
            </Labeled>
            <Labeled label="Driver" htmlFor="db-driver">
              <select
                id="db-driver"
                value={form.driver}
                onChange={(event) => update("driver", event.target.value)}
                className="field"
              >
                {DRIVERS.map((item) => (
                  <option key={item.value} value={item.value}>
                    {item.label}
                  </option>
                ))}
              </select>
            </Labeled>
            <Labeled label="Nama database" htmlFor="db-database">
              <input
                id="db-database"
                required
                value={form.database}
                onChange={(event) => update("database", event.target.value)}
                className="field"
                placeholder="nama_database"
              />
            </Labeled>
            <Labeled label="Host" htmlFor="db-host" hint={form.use_ssh ? "Pakai 127.0.0.1 bila lewat SSH." : undefined}>
              <input
                id="db-host"
                value={form.host}
                onChange={(event) => update("host", event.target.value)}
                className="field"
                placeholder="127.0.0.1"
              />
            </Labeled>
            <Labeled label="Port" htmlFor="db-port" hint="Kosongkan untuk port bawaan driver.">
              <input
                id="db-port"
                inputMode="numeric"
                value={form.port}
                onChange={(event) => update("port", event.target.value.replace(/\D/g, ""))}
                className="field"
                placeholder="5432"
              />
            </Labeled>
            <Labeled label="Nama pengguna" htmlFor="db-username">
              <input
                id="db-username"
                value={form.username}
                onChange={(event) => update("username", event.target.value)}
                className="field"
                autoComplete="off"
              />
            </Labeled>
            <Labeled
              label="Kata sandi"
              htmlFor="db-password"
              hint={form.id ? "Biarkan kosong untuk memakai kata sandi tersimpan." : undefined}
            >
              <input
                id="db-password"
                type="password"
                value={form.password}
                onChange={(event) => update("password", event.target.value)}
                className="field"
                autoComplete="new-password"
              />
            </Labeled>
            <Labeled label="Schema bawaan" htmlFor="db-schema" hint="Kosongkan untuk memakai schema bawaan driver.">
              <div className="flex gap-2">
                <input
                  id="db-schema"
                  list="db-schema-list"
                  value={form.schema}
                  onChange={(event) => update("schema", event.target.value)}
                  className="field"
                />
                <datalist id="db-schema-list">
                  {schemas.map((name) => (
                    <option key={name} value={name} />
                  ))}
                </datalist>
                <button
                  type="button"
                  onClick={() => loadSchemas.mutate(form)}
                  disabled={loadSchemas.isPending}
                  className="btn-quiet shrink-0 disabled:opacity-50"
                >
                  {loadSchemas.isPending ? "Memuat…" : "Ambil schema"}
                </button>
              </div>
            </Labeled>
            <Labeled label="Mode SSL" htmlFor="db-ssl" hint="Kosongkan untuk bawaan server.">
              <select
                id="db-ssl"
                value={form.ssl_mode}
                onChange={(event) => update("ssl_mode", event.target.value)}
                className="field"
              >
                <option value="">Bawaan</option>
                <option value="disable">Nonaktif</option>
                <option value="allow">Izinkan</option>
                <option value="prefer">Utamakan</option>
                <option value="require">Wajib</option>
                <option value="verify-ca">Verifikasi CA</option>
                <option value="verify-full">Verifikasi penuh</option>
              </select>
            </Labeled>
            <Labeled label="Batas waktu koneksi (detik)" htmlFor="db-timeout">
              <input
                id="db-timeout"
                inputMode="numeric"
                value={form.connection_timeout}
                onChange={(event) => update("connection_timeout", event.target.value.replace(/\D/g, ""))}
                className="field"
              />
            </Labeled>
          </div>

          <div className="mt-4">
            <Labeled label="Deskripsi" htmlFor="db-desc">
              <input
                id="db-desc"
                value={form.description}
                onChange={(event) => update("description", event.target.value)}
                className="field"
                placeholder="Keterangan singkat isi sumber data"
              />
            </Labeled>
          </div>

          <div className="mt-4">
            <Labeled
              label="Filter tabel"
              htmlFor="db-filters"
              hint="Satu pola regex per baris. Tabel yang tidak cocok disembunyikan dari AI dan pengguna."
            >
              <textarea
                id="db-filters"
                rows={3}
                value={form.table_filters}
                onChange={(event) => update("table_filters", event.target.value)}
                className="field font-mono text-[0.8125rem]"
                placeholder="^public\\."
              />
            </Labeled>
          </div>

          <div className="mt-4 flex flex-wrap gap-5">
            <Check
              checked={form.is_active}
              onChange={(value) => update("is_active", value)}
              label="Aktif"
            />
            <Check
              checked={form.is_default}
              onChange={(value) => update("is_default", value)}
              label="Jadikan sumber data utama"
            />
            <Check
              checked={form.use_ssh}
              onChange={(value) => update("use_ssh", value)}
              label="Lewat terowongan SSH"
            />
          </div>

          {form.use_ssh && (
            <fieldset className="mt-4 rounded-xl border border-line bg-canvas/60 p-4">
              <legend className="px-1 text-[0.8125rem] font-medium text-ink-soft">SSH</legend>
              <div className="grid gap-4 sm:grid-cols-2">
                <Labeled label="Host SSH" htmlFor="ssh-host">
                  <input
                    id="ssh-host"
                    required
                    value={form.ssh_host}
                    onChange={(event) => update("ssh_host", event.target.value)}
                    className="field"
                  />
                </Labeled>
                <Labeled label="Port SSH" htmlFor="ssh-port">
                  <input
                    id="ssh-port"
                    inputMode="numeric"
                    value={form.ssh_port}
                    onChange={(event) => update("ssh_port", event.target.value.replace(/\D/g, ""))}
                    className="field"
                  />
                </Labeled>
                <Labeled label="Nama pengguna SSH" htmlFor="ssh-user">
                  <input
                    id="ssh-user"
                    required
                    value={form.ssh_username}
                    onChange={(event) => update("ssh_username", event.target.value)}
                    className="field"
                  />
                </Labeled>
                <Labeled label="Autentikasi SSH" htmlFor="ssh-auth">
                  <select
                    id="ssh-auth"
                    value={form.ssh_auth_type}
                    onChange={(event) => update("ssh_auth_type", event.target.value)}
                    className="field"
                  >
                    <option value="password">Kata sandi</option>
                    <option value="key">Kunci privat</option>
                  </select>
                </Labeled>
                {form.ssh_auth_type === "password" ? (
                  <Labeled
                    label="Kata sandi SSH"
                    htmlFor="ssh-password"
                    hint={form.id ? "Biarkan kosong untuk memakai kata sandi tersimpan." : undefined}
                  >
                    <input
                      id="ssh-password"
                      type="password"
                      value={form.ssh_password}
                      onChange={(event) => update("ssh_password", event.target.value)}
                      className="field"
                      autoComplete="new-password"
                    />
                  </Labeled>
                ) : (
                  <div className="sm:col-span-2">
                    <Labeled
                      label="Kunci privat SSH"
                      htmlFor="ssh-key"
                      hint="Tempel isi kunci privat (PEM). Biarkan kosong bila kunci sudah tersimpan."
                    >
                      <textarea
                        id="ssh-key"
                        rows={4}
                        value={form.ssh_private_key}
                        onChange={(event) => update("ssh_private_key", event.target.value)}
                        className="field font-mono text-[0.75rem]"
                        placeholder="-----BEGIN OPENSSH PRIVATE KEY-----"
                      />
                    </Labeled>
                  </div>
                )}
              </div>
            </fieldset>
          )}

          {formError && (
            <p role="alert" className="mt-4 rounded-xl bg-danger-soft px-3.5 py-2.5 text-[0.875rem] text-danger">
              {formError}
            </p>
          )}
          {testResult && (
            <p
              className={`mt-4 rounded-xl px-3.5 py-2.5 text-[0.875rem] ${
                testResult.ok ? "bg-accent-soft text-ink" : "bg-danger-soft text-danger"
              }`}
            >
              {testResult.ok
                ? `Terhubung${testResult.version ? ` · ${testResult.version}` : ""}${
                    testResult.table_count != null ? ` · ${testResult.table_count} tabel` : ""
                  }`
                : testResult.message}
            </p>
          )}

          <div className="mt-5 flex flex-wrap gap-2">
            <button type="submit" disabled={save.isPending} className="btn-primary disabled:opacity-50">
              {save.isPending ? "Menyimpan…" : form.id ? "Simpan perubahan" : "Simpan sumber data"}
            </button>
            <button
              type="button"
              onClick={() => probeForm.mutate(form)}
              disabled={probeForm.isPending}
              className="btn-quiet disabled:opacity-50"
            >
              {probeForm.isPending ? "Memeriksa…" : "Uji koneksi"}
            </button>
            <button
              type="button"
              onClick={() => setForm({ ...EMPTY })}
              className="btn-quiet"
            >
              Kosongkan formulir
            </button>
          </div>
        </form>
      )}
    </div>
  );
}
