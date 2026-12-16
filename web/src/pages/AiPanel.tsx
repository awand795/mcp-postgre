import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import type { AiHealthCheck, AiProvider } from "../lib/types";
import { useToast } from "../components/ToastProvider";

/** Ubah waktu ISO menjadi keterangan singkat seperti "3 menit lalu". */
function since(value: string | null): string {
  if (!value) return "belum dipakai";
  const then = new Date(value).getTime();
  if (Number.isNaN(then)) return "belum dipakai";
  const minutes = Math.floor((Date.now() - then) / 60000);
  if (minutes < 1) return "baru saja";
  if (minutes < 60) return `${minutes} menit lalu`;
  const hours = Math.floor(minutes / 60);
  if (hours < 24) return `${hours} jam lalu`;
  return `${Math.floor(hours / 24)} hari lalu`;
}

/** Warna penanda sesuai hasil pemeriksaan. */
function healthTone(status: string): string {
  if (status === "ok") return "chip chip-accent";
  if (status === "rate_limited" || status === "warning") return "chip";
  return "chip chip-danger";
}

export function AiPanel() {
  const queryClient = useQueryClient();
  const toast = useToast();
  const [probe, setProbe] = useState<Record<number, AiHealthCheck>>({});
  const [newProvider, setNewProvider] = useState<{ name: string; code: string; base_url: string } | null>(
    null,
  );
  const [keyForm, setKeyForm] = useState<{ providerId: number; name: string; value: string } | null>(
    null,
  );
  const [modelForm, setModelForm] = useState<{
    providerId: number;
    modelName: string;
    displayName: string;
  } | null>(null);

  const providers = useQuery({
    queryKey: ["admin", "ai"],
    queryFn: () => api<AiProvider[]>("/admin/ai/providers"),
  });

  const refresh = () => queryClient.invalidateQueries({ queryKey: ["admin", "ai"] });

  const check = useMutation({
    mutationFn: (id: number) =>
      api<AiHealthCheck>(`/admin/ai/keys/${id}/health-check`, { method: "POST" }),
    onSuccess: (result, id) => {
      setProbe((prev) => ({ ...prev, [id]: result }));
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const toggleProvider = useMutation({
    mutationFn: (id: number) =>
      api<{ is_active: boolean }>(`/admin/ai/providers/${id}/toggle`, { method: "POST" }),
    onSuccess: refresh,
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const toggleModel = useMutation({
    mutationFn: (id: number) =>
      api<{ is_active: boolean }>(`/admin/ai/models/${id}/toggle`, { method: "POST" }),
    onSuccess: refresh,
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const removeProvider = useMutation({
    mutationFn: (id: number) =>
      api<{ message?: string }>(`/admin/ai/providers/${id}`, { method: "DELETE" }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Penyedia dihapus.");
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const removeModel = useMutation({
    mutationFn: (id: number) =>
      api<{ message?: string }>(`/admin/ai/models/${id}`, { method: "DELETE" }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Model dihapus.");
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const removeKey = useMutation({
    mutationFn: (id: number) => api<{ message?: string }>(`/admin/ai/keys/${id}`, { method: "DELETE" }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Kunci dihapus.");
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const resetLimit = useMutation({
    mutationFn: (id: number) =>
      api<{ message?: string }>(`/admin/ai/keys/${id}/reset-limit`, { method: "POST" }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Batas diatur ulang.");
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const addProvider = useMutation({
    mutationFn: (body: { name: string; code: string; base_url: string }) =>
      api<{ message?: string }>("/admin/ai/providers", {
        method: "POST",
        body: JSON.stringify({
          name: body.name,
          code: body.code,
          base_url: body.base_url.trim() || null,
        }),
      }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Penyedia ditambahkan.");
      setNewProvider(null);
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const addKey = useMutation({
    mutationFn: (body: { providerId: number; name: string; value: string }) =>
      api<{ message?: string }>("/admin/ai/keys", {
        method: "POST",
        body: JSON.stringify({
          provider_id: body.providerId,
          key_name: body.name,
          api_key: body.value,
        }),
      }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Kunci ditambahkan.");
      setKeyForm(null);
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  const addModel = useMutation({
    mutationFn: (body: { providerId: number; modelName: string; displayName: string }) =>
      api<{ message?: string }>("/admin/ai/models", {
        method: "POST",
        body: JSON.stringify({
          provider_id: body.providerId,
          model_name: body.modelName,
          display_name: body.displayName,
        }),
      }),
    onSuccess: (result) => {
      toast.push(result.message ?? "Model ditambahkan.");
      setModelForm(null);
      refresh();
    },
    onError: (error: Error) => toast.push(error.message, "error"),
  });

  return (
    <div className="grid gap-4">
      <section className="sheet p-5">
        <div className="flex flex-wrap items-start justify-between gap-3">
          <div>
            <h2 className="text-[0.9375rem] font-semibold text-ink">Model AI</h2>
            <p className="mt-1 text-[0.8125rem] text-muted">
              Mesin yang menyusun jawaban, beserta kunci aksesnya.
            </p>
          </div>
          <button
            type="button"
            onClick={() => setNewProvider({ name: "", code: "", base_url: "" })}
            className="btn-quiet"
          >
            Tambah penyedia
          </button>
        </div>
      </section>

      {providers.isLoading && <p className="text-[0.875rem] text-faint">Memuat…</p>}
      {providers.isError && (
        <p className="text-[0.875rem] text-danger">{(providers.error as Error).message}</p>
      )}

      {providers.data?.map((provider) => (
        <section key={provider.id} className="sheet p-5">
          <div className="flex flex-wrap items-center gap-2">
            <h3 className="text-[0.875rem] font-semibold text-ink">{provider.name}</h3>
            <span className="text-[0.75rem] text-faint">{provider.code}</span>
            {provider.is_built_in && <span className="chip">Bawaan</span>}
            {provider.is_active ? (
              <span className="chip chip-accent">Aktif</span>
            ) : (
              <span className="chip chip-danger">Nonaktif</span>
            )}
            <div className="ml-auto flex flex-wrap gap-2">
              <button
                type="button"
                onClick={() => toggleProvider.mutate(provider.id)}
                className="btn-quiet"
              >
                {provider.is_active ? "Nonaktifkan" : "Aktifkan"}
              </button>
              {!provider.is_built_in && (
                <button
                  type="button"
                  onClick={() => {
                    if (window.confirm(`Hapus ${provider.name} beserta model dan kuncinya?`)) {
                      removeProvider.mutate(provider.id);
                    }
                  }}
                  className="btn-quiet text-danger"
                >
                  Hapus
                </button>
              )}
            </div>
          </div>

          {provider.base_url && (
            <p className="mt-1 break-all text-[0.75rem] text-faint">{provider.base_url}</p>
          )}

          <div className="mt-4 border-t border-line/70 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h4 className="text-[0.8125rem] font-semibold text-ink">Model tersedia</h4>
              <button
                type="button"
                onClick={() =>
                  setModelForm({ providerId: provider.id, modelName: "", displayName: "" })
                }
                className="btn-quiet"
              >
                Tambah model
              </button>
            </div>

            {provider.models.length === 0 ? (
              <p className="mt-2 text-[0.8125rem] text-muted">Belum ada model.</p>
            ) : (
              <ul className="mt-2 space-y-1.5">
                {provider.models.map((model) => (
                  <li key={model.id} className="flex flex-wrap items-center gap-2">
                    <span className="text-[0.875rem] text-ink">
                      {model.display_name || model.model_name}
                    </span>
                    <span className="font-mono text-[0.7rem] text-faint">{model.model_name}</span>
                    {model.is_active ? (
                      <span className="chip chip-accent">Aktif</span>
                    ) : (
                      <span className="chip">Nonaktif</span>
                    )}
                    <div className="ml-auto flex gap-1">
                      <button
                        type="button"
                        onClick={() => toggleModel.mutate(model.id)}
                        className="btn-quiet"
                      >
                        {model.is_active ? "Matikan" : "Nyalakan"}
                      </button>
                      <button
                        type="button"
                        onClick={() => {
                          if (window.confirm(`Hapus model ${model.display_name}?`)) {
                            removeModel.mutate(model.id);
                          }
                        }}
                        className="btn-quiet text-danger"
                      >
                        Hapus
                      </button>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </div>

          <div className="mt-4 border-t border-line/70 pt-3">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <h4 className="text-[0.8125rem] font-semibold text-ink">Kunci akses</h4>
              <button
                type="button"
                onClick={() => setKeyForm({ providerId: provider.id, name: "", value: "" })}
                className="btn-quiet"
              >
                Tambah kunci
              </button>
            </div>

            {provider.keys.length === 0 ? (
              <p className="mt-2 text-[0.8125rem] text-muted">
                Belum ada kunci. Tanpa kunci, model ini tidak bisa dipakai.
              </p>
            ) : (
              <ul className="mt-2 space-y-2.5">
                {provider.keys.map((key) => {
                  const result = probe[key.id];
                  const busy = check.isPending && check.variables === key.id;
                  return (
                    <li key={key.id} className="border-b border-line/50 pb-2.5 last:border-0">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="text-[0.875rem] text-ink">{key.key_name}</span>
                        {key.is_active ? (
                          <span className="chip chip-accent">Aktif</span>
                        ) : (
                          <span className="chip">Nonaktif</span>
                        )}
                        {key.limit_reached && <span className="chip chip-danger">Batas tercapai</span>}
                        {!key.has_key && <span className="chip chip-danger">Nilai kosong</span>}
                      </div>
                      <p className="mt-0.5 text-[0.75rem] text-faint">
                        {[key.added_by_name ? `oleh ${key.added_by_name}` : null,
                          `${key.usage_count} pemakaian`,
                          `terakhir ${since(key.last_used_at)}`]
                          .filter(Boolean)
                          .join(" · ")}
                      </p>

                      <div className="mt-1.5 flex flex-wrap items-center gap-2">
                        <button
                          type="button"
                          onClick={() => check.mutate(key.id)}
                          disabled={busy}
                          className="btn-quiet"
                        >
                          {busy ? "Memeriksa…" : "Periksa kunci"}
                        </button>
                        {key.limit_reached && (
                          <button
                            type="button"
                            onClick={() => resetLimit.mutate(key.id)}
                            className="btn-quiet"
                          >
                            Atur ulang batas
                          </button>
                        )}
                        <button
                          type="button"
                          onClick={() => {
                            if (window.confirm(`Hapus kunci ${key.key_name}?`)) {
                              removeKey.mutate(key.id);
                            }
                          }}
                          className="btn-quiet text-danger"
                        >
                          Hapus
                        </button>
                      </div>

                      {result && (
                        <div className="mt-2 rounded-lg bg-canvas px-3 py-2">
                          <div className="flex flex-wrap items-center gap-2">
                            <span className={healthTone(result.status)}>{result.message}</span>
                            <span className="text-[0.7rem] text-faint">{result.latency_ms} ms</span>
                          </div>
                          {Object.keys(result.info).length > 0 && (
                            <dl className="mt-1.5 grid gap-x-4 gap-y-0.5 text-[0.7rem] sm:grid-cols-2">
                              {Object.entries(result.info).map(([label, value]) => (
                                <div key={label} className="flex justify-between gap-2">
                                  <dt className="text-faint">{label}</dt>
                                  <dd className="font-mono text-ink-soft">{value}</dd>
                                </div>
                              ))}
                            </dl>
                          )}
                          {result.error_detail && (
                            <p className="mt-1 text-[0.7rem] text-danger">{result.error_detail}</p>
                          )}
                        </div>
                      )}
                    </li>
                  );
                })}
              </ul>
            )}
          </div>
        </section>
      ))}

      {newProvider && (
        <section className="sheet p-5">
          <h2 className="text-[0.9375rem] font-semibold text-ink">Penyedia baru</h2>
          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">Nama</span>
              <input
                value={newProvider.name}
                onChange={(event) => setNewProvider({ ...newProvider, name: event.target.value })}
                className="field w-full"
              />
            </label>
            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">Kode</span>
              <input
                value={newProvider.code}
                onChange={(event) => setNewProvider({ ...newProvider, code: event.target.value })}
                placeholder="huruf kecil, angka, garis bawah"
                className="field w-full font-mono"
              />
            </label>
            <label className="block sm:col-span-2">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                Alamat dasar
              </span>
              <input
                value={newProvider.base_url}
                onChange={(event) =>
                  setNewProvider({ ...newProvider, base_url: event.target.value })
                }
                placeholder="https://api.contoh.co/v1"
                className="field w-full"
              />
            </label>
          </div>
          <div className="mt-4 flex gap-2">
            <button
              type="button"
              onClick={() => addProvider.mutate(newProvider)}
              disabled={addProvider.isPending}
              className="btn-primary disabled:opacity-50"
            >
              Simpan
            </button>
            <button type="button" onClick={() => setNewProvider(null)} className="btn-quiet">
              Batal
            </button>
          </div>
        </section>
      )}

      {keyForm && (
        <section className="sheet p-5">
          <h2 className="text-[0.9375rem] font-semibold text-ink">Kunci akses baru</h2>
          <p className="mt-1 text-[0.8125rem] text-muted">
            Nilai kunci disimpan di server dan tidak pernah ditampilkan lagi.
          </p>
          <div className="mt-3 grid gap-3">
            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">Nama</span>
              <input
                value={keyForm.name}
                onChange={(event) => setKeyForm({ ...keyForm, name: event.target.value })}
                placeholder="Misalnya: kunci produksi"
                className="field w-full"
              />
            </label>
            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                Nilai kunci
              </span>
              <input
                type="password"
                value={keyForm.value}
                onChange={(event) => setKeyForm({ ...keyForm, value: event.target.value })}
                className="field w-full font-mono"
                autoComplete="off"
              />
            </label>
          </div>
          <div className="mt-4 flex gap-2">
            <button
              type="button"
              onClick={() => addKey.mutate(keyForm)}
              disabled={addKey.isPending}
              className="btn-primary disabled:opacity-50"
            >
              Simpan
            </button>
            <button type="button" onClick={() => setKeyForm(null)} className="btn-quiet">
              Batal
            </button>
          </div>
        </section>
      )}

      {modelForm && (
        <section className="sheet p-5">
          <h2 className="text-[0.9375rem] font-semibold text-ink">Model baru</h2>
          <div className="mt-3 grid gap-3 sm:grid-cols-2">
            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                Nama untuk penyedia
              </span>
              <input
                value={modelForm.modelName}
                onChange={(event) =>
                  setModelForm({ ...modelForm, modelName: event.target.value })
                }
                placeholder="gpt-4o-mini"
                className="field w-full font-mono"
              />
            </label>
            <label className="block">
              <span className="mb-1 block text-[0.8125rem] font-medium text-ink-soft">
                Nama yang tampil
              </span>
              <input
                value={modelForm.displayName}
                onChange={(event) =>
                  setModelForm({ ...modelForm, displayName: event.target.value })
                }
                placeholder="Misalnya: Asisten cepat"
                className="field w-full"
              />
            </label>
          </div>
          <div className="mt-4 flex gap-2">
            <button
              type="button"
              onClick={() => addModel.mutate(modelForm)}
              disabled={addModel.isPending}
              className="btn-primary disabled:opacity-50"
            >
              Simpan
            </button>
            <button type="button" onClick={() => setModelForm(null)} className="btn-quiet">
              Batal
            </button>
          </div>
        </section>
      )}
    </div>
  );
}
