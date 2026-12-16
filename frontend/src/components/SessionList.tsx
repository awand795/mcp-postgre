import { useEffect, useState } from "react";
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
  const [menuId, setMenuId] = useState<string | null>(null);
  const queryClient = useQueryClient();
  const { push } = useToast();

  // Tutup menu titik tiga saat klik di luar atau tombol Escape ditekan.
  useEffect(() => {
    if (!menuId) return;
    function onClickOutside(event: MouseEvent) {
      const target = event.target as HTMLElement | null;
      if (target && target.closest("[data-session-menu]")) return;
      setMenuId(null);
    }
    function onKey(event: KeyboardEvent) {
      if (event.key === "Escape") setMenuId(null);
    }
    document.addEventListener("mousedown", onClickOutside);
    document.addEventListener("keydown", onKey);
    return () => {
      document.removeEventListener("mousedown", onClickOutside);
      document.removeEventListener("keydown", onKey);
    };
  }, [menuId]);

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
        <div className="session-row" data-active={isActive} data-session-menu>
          <button
            type="button"
            onClick={() => {
              setMenuId(null);
              onSelect(session.id);
              onClose?.();
            }}
            className="flex min-w-0 flex-1 items-center gap-1.5 truncate text-left"
            title={session.title}
          >
            {session.is_pinned && (
              <svg
                viewBox="0 0 16 16"
                fill="currentColor"
                aria-hidden="true"
                className="h-3 w-3 shrink-0 text-brand"
              >
                <path d="M9.6 1.8 14.2 6.4l-1.5.5-2.4 2.4.4 2.9-1.1 1.1-2.6-2.6-3.6 3.6-.7-.7L6.3 10 3.7 7.4 4.8 6.3l2.9.4 2.4-2.4.5-1.5Z" />
              </svg>
            )}
            <span className="truncate">{session.title}</span>
          </button>

          <button
            type="button"
            aria-label={`Opsi ${session.title}`}
            title="Opsi"
            aria-haspopup="menu"
            aria-expanded={menuId === session.id}
            aria-controls={`session-menu-${session.id}`}
            onClick={(event) => {
              event.stopPropagation();
              setMenuId(menuId === session.id ? null : session.id);
            }}
            className="session-more"
          >
            <svg viewBox="0 0 16 16" fill="currentColor" aria-hidden="true" className="h-3.5 w-3.5">
              <circle cx="8" cy="3.2" r="1.3" />
              <circle cx="8" cy="8" r="1.3" />
              <circle cx="8" cy="12.8" r="1.3" />
            </svg>
          </button>

          {menuId === session.id && (
            <div className="session-menu" role="menu" id={`session-menu-${session.id}`}>
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setMenuId(null);
                  setRenaming(session.id);
                  setDraft(session.title);
                }}
              >
                <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="h-3.5 w-3.5">
                  <path
                    d="M11.3 2.3a1.6 1.6 0 0 1 2.3 2.3L5.8 12.4l-3.1.7.7-3.1 7.9-7.7Z"
                    stroke="currentColor"
                    strokeWidth="1.4"
                    strokeLinejoin="round"
                  />
                </svg>
                Ganti judul
              </button>
              <button
                type="button"
                role="menuitem"
                onClick={() => {
                  setMenuId(null);
                  pin.mutate(session.id);
                }}
              >
                <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="h-3.5 w-3.5">
                  <path
                    d="M9.5 2.2 13.8 6.5l-1.4.4-2.2 2.2.4 2.7-1 .9-2.4-2.4-3.3 3.3-.5-.5 3.3-3.3-2.4-2.4.9-1 2.7.4 2.2-2.2.4-1.4Z"
                    stroke="currentColor"
                    strokeWidth="1.3"
                    strokeLinejoin="round"
                  />
                </svg>
                {session.is_pinned ? "Lepas sematan" : "Sematkan"}
              </button>
              <button
                type="button"
                role="menuitem"
                className="menu-danger"
                onClick={() => {
                  setMenuId(null);
                  remove.mutate(session.id);
                }}
              >
                <svg viewBox="0 0 16 16" fill="none" aria-hidden="true" className="h-3.5 w-3.5">
                  <path
                    d="M2.8 4.5h10.4M6.2 4.5V3.2c0-.5.4-.9.9-.9h1.8c.5 0 .9.4.9.9v1.3m-6 0 .6 8.1c0 .5.4.9.9.9h3.4c.5 0 .9-.4.9-.9l.6-8.1"
                    stroke="currentColor"
                    strokeWidth="1.3"
                    strokeLinecap="round"
                  />
                </svg>
                Hapus
              </button>
            </div>
          )}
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
          className="flex w-full items-center gap-2 rounded-full border border-accent/25 bg-accent-soft px-3.5 py-2 text-[0.8125rem] font-semibold text-accent-deep shadow-[0_1px_2px_rgba(37,99,235,0.08)] transition-colors hover:border-accent/50 hover:bg-accent/15"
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
