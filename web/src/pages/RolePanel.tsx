import { useMemo, useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import type { AdminRole, AvailableTable, RolePermission } from "../lib/types";

const keyOf = (table: AvailableTable) =>
  `${table.database_code}|${table.schema_name}|${table.table_name}`;

/** Daftar peran di kiri, pengaturan nama, keterangan, dan data yang boleh
 *  dilihat di kanan. Polanya mengikuti halaman peran aplikasi lama. */
export function RolePanel() {
  const queryClient = useQueryClient();
  const [selectedId, setSelectedId] = useState<number | null>(null);
  const [draftName, setDraftName] = useState("");
  const [draftDescription, setDraftDescription] = useState("");
  const [creating, setCreating] = useState(false);
  const [newName, setNewName] = useState("");
  const [newDescription, setNewDescription] = useState("");
  const [allowed, setAllowed] = useState<Set<string> | null>(null);
  const [notice, setNotice] = useState<string | null>(null);

  const roles = useQuery({
    queryKey: ["admin", "roles"],
    queryFn: () => api<AdminRole[]>("/admin/roles"),
  });

  const tables = useQuery({
    queryKey: ["admin", "tables"],
    queryFn: () => api<AvailableTable[]>("/admin/tables"),
  });

  const permissions = useQuery({
    queryKey: ["admin", "roles", selectedId, "permissions"],
    queryFn: () => api<RolePermission[]>(`/admin/roles/${selectedId}/permissions`),
    enabled: selectedId !== null,
  });

  const selected = roles.data?.find((role) => role.id === selectedId) ?? null;

  // Pilihan izin dimuat ulang setiap kali peran berganti atau datanya berubah.
  const permissionKey = useMemo(
    () =>
      permissions.data
        ? `${selectedId}:${permissions.data.map((p) => p.id).join(",")}`
        : "",
    [permissions.data, selectedId],
  );
  const [loadedKey, setLoadedKey] = useState("");
  if (permissions.data && permissionKey !== loadedKey) {
    setLoadedKey(permissionKey);
    const next = new Set<string>();
    for (const p of permissions.data) {
      if (p.database_code && p.schema_name) {
        next.add(`${p.database_code}|${p.schema_name}|${p.table_name}`);
      }
    }
    setAllowed(next);
  }

  const selectRole = (role: AdminRole) => {
    setSelectedId(role.id);
    setDraftName(role.name);
    setDraftDescription(role.description ?? "");
    setAllowed(null);
    setLoadedKey("");
    setNotice(null);
  };

  const refresh = () => {
    queryClient.invalidateQueries({ queryKey: ["admin", "roles"] });
    queryClient.invalidateQueries({ queryKey: ["admin", "tables"] });
  };

  const createRole = useMutation({
    mutationFn: () =>
      api<AdminRole>("/admin/roles", {
        method: "POST",
        body: JSON.stringify({ name: newName, description: newDescription }),
      }),
    onSuccess: (role) => {
      setCreating(false);
      setNewName("");
      setNewDescription("");
      setNotice(`Peran "${role.name}" ditambahkan.`);
      refresh();
      selectRole(role);
      queryClient.setQueryData<AdminRole[]>(["admin", "roles"], (prev) =>
        prev ? [...prev, role] : [role],
      );
    },
  });

  const saveRole = useMutation({
    mutationFn: () =>
      api<AdminRole>(`/admin/roles/${selectedId}`, {
        method: "PUT",
        body: JSON.stringify({ name: draftName, description: draftDescription }),
      }),
    onSuccess: () => {
      setNotice("Perubahan peran disimpan.");
      refresh();
    },
  });

  const deleteRole = useMutation({
    mutationFn: (id: number) => api(`/admin/roles/${id}`, { method: "DELETE" }),
    onSuccess: () => {
      setSelectedId(null);
      setNotice("Peran dihapus.");
      refresh();
    },
  });

  const savePermissions = useMutation({
    mutationFn: () =>
      api(`/admin/roles/${selectedId}/permissions`, {
        method: "POST",
        body: JSON.stringify({ tables: [...(allowed ?? [])] }),
      }),
    onSuccess: () => {
      queryClient.invalidateQueries({
        queryKey: ["admin", "roles", selectedId, "permissions"],
      });
      setNotice("Akses data disimpan.");
    },
  });

  const toggle = (key: string) => {
    setAllowed((prev) => {
      const next = new Set(prev ?? []);
      if (next.has(key)) next.delete(key);
      else next.add(key);
      return next;
    });
    setNotice(null);
  };

  // Kelompokkan tabel per sumber data lalu per skema untuk tampilan pohon.
  const grouped = useMemo(() => {
    const map = new Map<
      string,
      { name: string; schemas: Map<string, AvailableTable[]> }
    >();
    for (const table of tables.data ?? []) {
      const group = map.get(table.database_code) ?? {
        name: table.database_name,
        schemas: new Map<string, AvailableTable[]>(),
      };
      const list = group.schemas.get(table.schema_name) ?? [];
      list.push(table);
      group.schemas.set(table.schema_name, list);
      map.set(table.database_code, group);
    }
    return [...map.entries()];
  }, [tables.data]);

  const failure =
    createRole.error ?? saveRole.error ?? deleteRole.error ?? savePermissions.error;

  return (
    <div className="grid gap-4 lg:grid-cols-[16rem_1fr]">
      <section className="sheet p-4">
        <div className="flex items-center justify-between">
          <h2 className="text-[0.9375rem] font-semibold text-ink">Peran</h2>
          <button
            type="button"
            onClick={() => setCreating((open) => !open)}
            className="btn-quiet"
          >
            {creating ? "Batal" : "Tambah"}
          </button>
        </div>

        {creating && (
          <form
            className="mt-3 grid gap-2"
            onSubmit={(event) => {
              event.preventDefault();
              createRole.mutate();
            }}
          >
            <input
              className="field py-2 text-[0.875rem]"
              placeholder="Nama peran"
              value={newName}
              onChange={(event) => setNewName(event.target.value)}
              required
            />
            <input
              className="field py-2 text-[0.875rem]"
              placeholder="Keterangan (opsional)"
              value={newDescription}
              onChange={(event) => setNewDescription(event.target.value)}
            />
            <button
              type="submit"
              className="btn-primary py-2 text-[0.875rem]"
              disabled={createRole.isPending}
            >
              {createRole.isPending ? "Menyimpan…" : "Simpan peran"}
            </button>
          </form>
        )}

        {roles.isLoading && <p className="mt-3 text-[0.875rem] text-muted">Memuat…</p>}
        <ul className="mt-2 space-y-1">
          {(roles.data ?? []).map((role) => (
            <li key={role.id}>
              <button
                type="button"
                onClick={() => selectRole(role)}
                className={`w-full rounded-lg px-2.5 py-2 text-left text-[0.875rem] transition-colors ${
                  role.id === selectedId
                    ? "bg-accent-soft text-accent-deep"
                    : "text-ink hover:bg-canvas-deep"
                }`}
              >
                <span className="block font-semibold">{role.name}</span>
                {role.description && (
                  <span className="mt-0.5 block text-[0.75rem] text-muted">
                    {role.description}
                  </span>
                )}
              </button>
            </li>
          ))}
        </ul>
        {roles.data?.length === 0 && (
          <p className="mt-2 text-[0.875rem] text-muted">Belum ada peran.</p>
        )}
      </section>

      <section className="sheet p-4">
        {!selected && (
          <p className="text-[0.875rem] text-muted">
            Pilih peran untuk mengatur akses datanya.
          </p>
        )}

        {selected && (
          <>
            <div className="flex flex-wrap items-start justify-between gap-2">
              <div>
                <h2 className="text-[0.9375rem] font-semibold text-ink">{selected.name}</h2>
                <p className="mt-0.5 text-[0.8125rem] text-muted">
                  Peran menentukan data apa yang boleh dilihat.
                </p>
              </div>
              <button
                type="button"
                onClick={() => deleteRole.mutate(selected.id)}
                disabled={deleteRole.isPending}
                className="btn-quiet text-danger"
              >
                Hapus peran
              </button>
            </div>

            <form
              className="mt-3 grid gap-2 sm:grid-cols-[1fr_1fr_auto]"
              onSubmit={(event) => {
                event.preventDefault();
                saveRole.mutate();
              }}
            >
              <input
                className="field py-2 text-[0.875rem]"
                value={draftName}
                onChange={(event) => setDraftName(event.target.value)}
                placeholder="Nama peran"
                required
              />
              <input
                className="field py-2 text-[0.875rem]"
                value={draftDescription}
                onChange={(event) => setDraftDescription(event.target.value)}
                placeholder="Keterangan (opsional)"
              />
              <button
                type="submit"
                className="btn-primary py-2 text-[0.875rem]"
                disabled={saveRole.isPending}
              >
                {saveRole.isPending ? "Menyimpan…" : "Simpan"}
              </button>
            </form>

            <div className="mt-5 border-t border-line pt-4">
              <h3 className="text-[0.9375rem] font-semibold text-ink">
                Data yang boleh dilihat
              </h3>
              <p className="mt-0.5 text-[0.8125rem] text-muted">
                Centang tabel yang boleh dipakai peran ini saat bertanya.
              </p>

              {tables.isLoading && (
                <p className="mt-3 text-[0.875rem] text-muted">Memuat daftar data…</p>
              )}
              {tables.isError && (
                <p className="mt-3 text-[0.875rem] text-danger">
                  {(tables.error as Error).message}
                </p>
              )}

              {permissions.isLoading && selectedId !== null && (
                <p className="mt-3 text-[0.875rem] text-muted">Memuat akses…</p>
              )}

              <div className="scroll-thin mt-3 max-h-[24rem] space-y-4 overflow-y-auto pr-1">
                {grouped.map(([code, group]) => (
                  <div key={code}>
                    <p className="text-[0.8125rem] font-semibold text-ink-soft">
                      {group.name}
                    </p>
                    {[...group.schemas.entries()].map(([schema, list]) => (
                      <div key={schema} className="mt-1.5 pl-2">
                        <p className="text-[0.75rem] text-faint">{schema}</p>
                        <ul className="mt-1 space-y-0.5">
                          {list.map((table) => {
                            const key = keyOf(table);
                            return (
                              <li key={key}>
                                <label className="flex cursor-pointer items-center gap-2 rounded-md px-1.5 py-1 text-[0.875rem] text-ink hover:bg-canvas-deep">
                                  <input
                                    type="checkbox"
                                    className="accent-[var(--color-accent)]"
                                    checked={allowed?.has(key) ?? false}
                                    onChange={() => toggle(key)}
                                  />
                                  <span>{table.table_name}</span>
                                  {table.table_type === "view" && (
                                    <span className="chip">tampilan</span>
                                  )}
                                </label>
                              </li>
                            );
                          })}
                        </ul>
                      </div>
                    ))}
                  </div>
                ))}
                {tables.data?.length === 0 && (
                  <p className="text-[0.875rem] text-muted">Belum ada data yang bisa dipilih.</p>
                )}
              </div>

              <div className="mt-4 flex flex-wrap items-center gap-2">
                <button
                  type="button"
                  onClick={() => savePermissions.mutate()}
                  disabled={savePermissions.isPending || allowed === null}
                  className="btn-primary py-2 text-[0.875rem]"
                >
                  {savePermissions.isPending ? "Menyimpan…" : "Simpan akses"}
                </button>
                {notice && <span className="text-[0.8125rem] text-muted">{notice}</span>}
              </div>
              {failure && (
                <p className="mt-2 text-[0.8125rem] text-danger">
                  {(failure as Error).message}
                </p>
              )}
            </div>
          </>
        )}
      </section>
    </div>
  );
}
