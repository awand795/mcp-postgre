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
  onClose?: () => void;
}

export function SessionList({ activeId, onSelect, onNew, onClose }: Props) {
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
      push("Percakapan dihapus.", "success");
      invalidate();
    },
    onError: (err: Error) => push(err.message, "error"),
  });

  const rename = useMutation({
    mutationFn: ({ id, title }: { id: string; title: string }) =>
      api(`/sessions/${id}`, { method: "PUT", body: JSON.stringify({ title }) }),
    onSuccess: () => {
      setRenaming(null);
      invalidate();
    },
    onError: (err: Error) => push(err.message, "error"),
  });

  const items = sessions.data ?? [];
  const pinned = items.filter((item) => item.is_pinned);
  const rest = items.filter((item) => !item.is_pinned);

  function commitRename(id: string) {
    const title = draft.trim();
    if (title && title.length <= 255) rename.mutate({ id, title });
    else setRenaming(null);
  }

  function renderItem(session: SessionSummary) {
    const isActive = session.id === activeId;

    if (renaming === session.id) {
      return (
        <li key={session.id}>
          <input
            autoFocus
            value={draft}
            onChange={(event) => setDraft(event.target.value)}
            onBlur={() => commitRename(session.id)}
            onKeyDown={(event) => {
              if (event.key === "Enter") commitRename(session.id);
              if (event.key === "Escape") setRenaming(null);
            }}
            maxLength={255}
            aria-label="Judul percakapan"
            className="w-full rounded-lg border border-accent bg-surface px-2 py-1.5 text-[0.8438rem] outline-none"
          />
        </li>
      );
    }

    return (
      <li key={session.id}>
        <div className="session-row" data-active={isActive}>
          <button
            type="button"
            onClick={() => {
              onSelect(session.id);
              onClose?.();
            }}
            className="min-w-0 flex-1 truncate text-left"
            title={session.title}
          >
            {session.title}
          </button>

          <span className="session-actions shrink-0">
            <button
              type="button"
              title={session.is_pinned ? "Lepas sematan" : "Sematkan"}
              aria-label={session.is_pinned ? "Lepas sematan" : "Sematkan"}
              onClick={() => pin.mutate(session.id)}
              className={`rounded px-1 text-[0.75rem] leading-none ${
                session.is_pinned ? "text-accent" : "text-faint hover:text-ink"
              }`}
            >
              {session.is_pinned ? "★" : "☆"}
            </button>
            <button
              type="button"
              title="Ganti judul"
              aria-label={`Ganti judul ${session.title}`}
              onClick={() => {
                setRenaming(session.id);
                setDraft(session.title);
              }}
              className="rounded px-1 text-[0.75rem] leading-none text-faint hover:text-ink"
            >
              ✎
            </button>
            <button
              type="button"
              title="Hapus"
              aria-label={`Hapus ${session.title}`}
              onClick={() => remove.mutate(session.id)}
              className="rounded px-1 text-[0.75rem] leading-none text-faint hover:text-danger"
            >
              ✕
            </button>
          </span>
        </div>
      </li>
    );
  }

  return (
    <nav className="flex h-full w-full flex-col bg-canvas-deep/60" aria-label="Riwayat percakapan">
      <div className="px-3 pt-3">
        <button
          type="button"
          onClick={() => {
            onNew();
            onClose?.();
          }}
          className="flex w-full items-center gap-2 rounded-full bg-surface px-3.5 py-2 text-[0.8125rem] font-semibold text-ink shadow-[0_1px_2px_rgba(26,32,28,0.06)] transition-colors hover:bg-white"
        >
          <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="h-3.5 w-3.5 text-accent">
            <path
              d="M8 3.5v9M3.5 8h9"
              stroke="currentColor"
              strokeWidth="1.9"
              strokeLinecap="round"
            />
          </svg>
          Percakapan baru
        </button>

        <label htmlFor="session-search" className="sr-only">
          Cari percakapan
        </label>
        <input
          id="session-search"
          type="search"
          value={search}
          onChange={(event) => setSearch(event.target.value)}
          placeholder="Cari"
          className="mt-2 w-full rounded-full bg-transparent px-3.5 py-1.5 text-[0.8125rem] text-ink outline-none placeholder:text-faint focus:bg-surface"
        />
      </div>

      <div className="scroll-thin mt-1 flex-1 overflow-y-auto px-2 pb-3">
        {sessions.isLoading && <p className="px-2 py-3 text-[0.8125rem] text-faint">Memuat…</p>}

        {sessions.isError && (
          <p className="px-2 py-3 text-[0.8125rem] leading-relaxed text-danger">
            Riwayat gagal dimuat. {(sessions.error as Error).message}
          </p>
        )}

        {!sessions.isLoading && items.length === 0 && (
          <p className="px-2 py-4 text-[0.8125rem] leading-relaxed text-faint">
            {search ? `Tidak ada yang cocok dengan “${search}”.` : "Belum ada percakapan."}
          </p>
        )}

        {pinned.length > 0 && (
          <>
            <p className="px-2 pt-2 pb-1 text-[0.6875rem] font-semibold tracking-wide text-faint uppercase">
              Disematkan
            </p>
            <ul className="space-y-0.5">{pinned.map(renderItem)}</ul>
          </>
        )}

        {rest.length > 0 && (
          <>
            {pinned.length > 0 && (
              <p className="px-2 pt-3 pb-1 text-[0.6875rem] font-semibold tracking-wide text-faint uppercase">
                Semua
              </p>
            )}
            <ul className="space-y-0.5">{rest.map(renderItem)}</ul>
          </>
        )}

        {items.length > 0 && (
          <p className="px-2 pt-3 text-[0.6875rem] text-faint">
            {relativeDay(items[0].updated_at)}
          </p>
        )}
      </div>
    </nav>
  );
}
