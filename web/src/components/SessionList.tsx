import { useState } from "react";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { relativeDay } from "../lib/format";
import type { SessionSummary } from "../lib/types";
import { useToast } from "./ToastProvider";

interface Props {
  activeId: string | null;
  onSelect: (id: string) => void;
  onNew: () => void;
}

export function SessionList({ activeId, onSelect, onNew }: Props) {
  const [search, setSearch] = useState("");
  const [renaming, setRenaming] = useState<string | null>(null);
  const [draft, setDraft] = useState("");
  const queryClient = useQueryClient();
  const { push } = useToast();

  const sessions = useQuery({
    queryKey: ["sessions", search],
    queryFn: () =>
      api<SessionSummary[]>(
        `/sessions?limit=60${search ? `&q=${encodeURIComponent(search)}` : ""}`,
      ),
  });

  const invalidate = () => {
    void queryClient.invalidateQueries({ queryKey: ["sessions"] });
  };

  const pin = useMutation({
    mutationFn: (id: string) => api(`/sessions/${id}/pin`, { method: "POST" }),
    onSuccess: invalidate,
    onError: (err: Error) => push(err.message, "error"),
  });

  const remove = useMutation({
    mutationFn: (id: string) => api(`/sessions/${id}`, { method: "DELETE" }),
    onSuccess: () => {
      push("Obrolan dihapus.", "success");
      invalidate();
    },
    onError: (err: Error) => push(err.message, "error"),
  });

  const rename = useMutation({
    mutationFn: ({ id, title }: { id: string; title: string }) =>
      api(`/sessions/${id}`, { method: "PUT", body: JSON.stringify({ title }) }),
    onSuccess: () => {
      setRenaming(null);
      push("Judul diperbarui.", "success");
      invalidate();
    },
    onError: (err: Error) => push(err.message, "error"),
  });

  const items = sessions.data ?? [];

  return (
    <nav className="flex h-full w-full flex-col bg-white" aria-label="Riwayat obrolan">
      <div className="border-b border-mist-deep px-3 py-3">
        <button
          type="button"
          onClick={onNew}
          className="w-full border border-ink bg-ink px-3 py-2 font-mono text-[11px] tracking-wide text-white uppercase transition-colors hover:bg-ink-soft"
        >
          + Obrolan baru
        </button>

        <label htmlFor="session-search" className="sr-only">
          Cari riwayat
        </label>
        <input
          id="session-search"
          type="search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="Cari riwayat…"
          className="mt-2 w-full border border-mist-deep bg-mist/50 px-2.5 py-1.5 font-mono text-[11px] outline-none focus:border-steel"
        />
      </div>

      <div className="scroll-thin flex-1 overflow-y-auto">
        {sessions.isLoading && (
          <p className="px-3 py-4 font-mono text-[11px] text-neutral-500">memuat riwayat…</p>
        )}

        {sessions.isError && (
          <p className="px-3 py-4 text-[12px] text-signal">
            Riwayat tidak bisa dimuat. {(sessions.error as Error).message}
          </p>
        )}

        {!sessions.isLoading && items.length === 0 && (
          <p className="px-3 py-6 text-[12px] leading-relaxed text-neutral-500">
            {search
              ? `Tidak ada obrolan yang cocok dengan “${search}”.`
              : "Belum ada obrolan. Mulai dari pertanyaan pertama Anda."}
          </p>
        )}

        <ul>
          {items.map((session) => {
            const isActive = session.id === activeId;

            return (
              <li key={session.id} className="group relative border-b border-mist-deep/60">
                {renaming === session.id ? (
                  <form
                    className="px-3 py-2"
                    onSubmit={(event) => {
                      event.preventDefault();
                      if (draft.trim()) rename.mutate({ id: session.id, title: draft.trim() });
                    }}
                  >
                    <input
                      autoFocus
                      value={draft}
                      maxLength={255}
                      onChange={(event) => setDraft(event.target.value)}
                      onKeyDown={(event) => {
                        if (event.key === "Escape") setRenaming(null);
                      }}
                      aria-label="Judul baru"
                      className="w-full border border-steel bg-white px-2 py-1 text-[12.5px] outline-none"
                    />
                    <div className="mt-1.5 flex gap-2 font-mono text-[10px] uppercase">
                      <button type="submit" className="text-steel hover:underline">
                        simpan
                      </button>
                      <button
                        type="button"
                        onClick={() => setRenaming(null)}
                        className="text-neutral-500 hover:underline"
                      >
                        batal
                      </button>
                    </div>
                  </form>
                ) : (
                  <button
                    type="button"
                    onClick={() => onSelect(session.id)}
                    aria-current={isActive ? "true" : undefined}
                    className={`w-full px-3 py-2.5 text-left transition-colors ${
                      isActive ? "bg-brass/10" : "hover:bg-mist/70"
                    }`}
                  >
                    <span className="flex items-start gap-1.5">
                      {session.is_pinned && (
                        <span
                          className="mt-0.5 font-mono text-[10px] text-brass"
                          title="Disematkan"
                          aria-label="Disematkan"
                        >
                          ★
                        </span>
                      )}
                      <span className="line-clamp-2 text-[12.5px] leading-snug text-ink">
                        {session.title}
                      </span>
                    </span>
                    <span className="mt-1 block font-mono text-[10px] text-neutral-400">
                      {relativeDay(session.updated_at)}
                    </span>
                  </button>
                )}

                {renaming !== session.id && (
                  <div className="absolute top-1.5 right-1.5 hidden gap-1 group-hover:flex group-focus-within:flex">
                    <button
                      type="button"
                      title="Sematkan"
                      aria-label={`Sematkan ${session.title}`}
                      onClick={() => pin.mutate(session.id)}
                      className="bg-white/95 px-1 font-mono text-[10px] text-neutral-500 hover:text-brass"
                    >
                      ★
                    </button>
                    <button
                      type="button"
                      title="Ubah judul"
                      aria-label={`Ubah judul ${session.title}`}
                      onClick={() => {
                        setRenaming(session.id);
                        setDraft(session.title);
                      }}
                      className="bg-white/95 px-1 font-mono text-[10px] text-neutral-500 hover:text-ink"
                    >
                      ✎
                    </button>
                    <button
                      type="button"
                      title="Hapus"
                      aria-label={`Hapus ${session.title}`}
                      onClick={() => remove.mutate(session.id)}
                      className="bg-white/95 px-1 font-mono text-[10px] text-neutral-500 hover:text-signal"
                    >
                      ✕
                    </button>
                  </div>
                )}
              </li>
            );
          })}
        </ul>
      </div>
    </nav>
  );
}
