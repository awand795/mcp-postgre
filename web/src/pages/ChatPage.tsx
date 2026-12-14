import { useEffect, useMemo, useRef } from "react";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { api } from "../lib/api";
import { useChat } from "../lib/useChat";
import type { ChatMessage, SessionDetail, ToolCall, ToolResult } from "../lib/types";
import { useAuth } from "../lib/auth";
import { Composer } from "../components/Composer";
import { MessageBubble } from "../components/MessageBubble";
import { SessionList } from "../components/SessionList";

const TOOL_TABLES: Record<string, string> = {
  list_schemas: "pg_namespace",
  search_tables: "information_schema",
  describe_table: "pg_attribute",
  run_sql: "hasil query",
};

function SchemaRail({ calls }: { calls: ToolCall[] }) {
  const active = calls.at(-1);

  return (
    <aside
      className="schema-rail hidden w-56 shrink-0 flex-col border-r border-ink-line lg:flex"
      aria-label="Jejak pembacaan skema"
    >
      <div className="border-b border-ink-line px-3 py-3">
        <p className="text-[10px] tracking-[0.18em] text-neutral-500 uppercase">jejak skema</p>
        <p className="mt-1 text-[11px] text-neutral-400">
          {active ? "sedang dibaca" : "menunggu pertanyaan"}
        </p>
      </div>

      <div className="flex-1 overflow-y-auto py-2">
        {calls.length === 0 ? (
          <p className="px-3 py-2 text-[11px] leading-relaxed text-neutral-600">
            Setiap tool yang dipanggil model akan tercatat di sini, lengkap dengan objek yang
            disentuhnya.
          </p>
        ) : (
          <ol>
            {calls.map((call, index) => (
              <li
                key={call.id}
                className="schema-row"
                data-active={index === calls.length - 1}
              >
                <span className="schema-index">{String(index + 1).padStart(2, "0")}</span>
                <span className="min-w-0 flex-1">
                  <span className="block truncate text-[11px]">{call.name}</span>
                  <span className="block truncate text-[10px] text-neutral-500">
                    {TOOL_TABLES[call.name] ?? "objek data"}
                  </span>
                </span>
                <span
                  className="text-[10px]"
                  style={{
                    color:
                      call.status === "success"
                        ? "#7f9c86"
                        : call.status === "error"
                          ? "#cf8579"
                          : "#8fb0c2",
                  }}
                >
                  {call.status === "success" ? "ok" : call.status === "error" ? "err" : "···"}
                </span>
              </li>
            ))}
          </ol>
        )}
      </div>

      <div className="border-t border-ink-line px-3 py-2 text-[10px] leading-relaxed text-neutral-500">
        SQL dibatasi ke perintah baca. Penulisan data tidak diizinkan.
      </div>
    </aside>
  );
}

function EmptyState({ onPick }: { onPick: (text: string) => void }) {
  const prompts = [
    {
      label: "Penjualan per cabang",
      text: "Tampilkan penjualan per cabang untuk bulan lalu, urut dari terbesar.",
    },
    {
      label: "Produk terlaris",
      text: "Sepuluh produk dengan penjualan tertinggi tahun ini.",
    },
    {
      label: "Piutang pelanggan",
      text: "Pelanggan dengan saldo piutang terbesar beserta umur piutangnya.",
    },
    {
      label: "Struktur tabel",
      text: "Jelaskan struktur tabel penjualan beserta relasinya.",
    },
  ];

  return (
    <div className="mx-auto max-w-lg py-16">
      <p className="eyebrow">mulai dari sini</p>
      <h2 className="mt-3 font-display text-2xl leading-tight font-600 tracking-tight">
        Ajukan pertanyaan bisnis, bukan perintah SQL.
      </h2>
      <p className="mt-3 text-[14px] leading-relaxed text-neutral-600">
        DarkoAI membaca skema, menyusun query, lalu menampilkan hasilnya sebagai tabel yang
        bisa diperiksa. Setiap langkahnya terlihat.
      </p>

      <ul className="mt-8 grid gap-2 sm:grid-cols-2">
        {prompts.map((prompt) => (
          <li key={prompt.label}>
            <button
              type="button"
              onClick={() => onPick(prompt.text)}
              className="sheet h-full w-full px-3 py-2.5 text-left transition-colors hover:border-steel"
            >
              <span className="block font-mono text-[10px] tracking-wide text-steel uppercase">
                contoh
              </span>
              <span className="mt-1 block text-[13px] leading-snug text-ink">
                {prompt.label}
              </span>
            </button>
          </li>
        ))}
      </ul>
    </div>
  );
}

function parseToolResults(raw: string | null): ToolResult[] {
  if (!raw) return [];
  try {
    const parsed: unknown = JSON.parse(raw);
    return Array.isArray(parsed) ? (parsed as ToolResult[]) : [];
  } catch {
    return [];
  }
}

function toChatMessages(detail: SessionDetail): ChatMessage[] {
  return detail.history.map((message) => ({
    id: `h${message.id}`,
    role: message.role,
    content: message.content ?? "",
    toolCalls: [],
    toolResults: parseToolResults(message.tool_results),
    createdAt: message.created_at,
  }));
}

export function ChatPage({
  activeSession,
  onSessionChange,
}: {
  activeSession: string | null;
  onSessionChange: (id: string | null) => void;
}) {
  const { user } = useAuth();
  const chat = useChat();
  const bottomRef = useRef<HTMLDivElement>(null);
  const queryClient = useQueryClient();

  const detail = useQuery({
    queryKey: ["session", activeSession],
    queryFn: () => api<SessionDetail>(`/sessions/${activeSession}`),
    enabled: Boolean(activeSession),
  });

  useEffect(() => {
    if (!detail.data) return;
    chat.hydrate(detail.data.session.id, toChatMessages(detail.data));
    // hydrate hanya saat sesi berganti
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [detail.data]);

  // Sinkronkan sesi baru dari stream ke URL.
  useEffect(() => {
    if (chat.sessionId && chat.sessionId !== activeSession) {
      onSessionChange(chat.sessionId);
    }
  }, [chat.sessionId, activeSession, onSessionChange]);

  // Segarkan riwayat setelah percakapan selesai agar judul baru muncul di sidebar.
  const wasStreaming = useRef(false);
  useEffect(() => {
    if (wasStreaming.current && !chat.streaming) {
      void queryClient.invalidateQueries({ queryKey: ["sessions"] });
      if (chat.sessionId) {
        void queryClient.invalidateQueries({ queryKey: ["session", chat.sessionId] });
      }
    }
    wasStreaming.current = chat.streaming;
  }, [chat.streaming, chat.sessionId, queryClient]);

  const lastMessageLength = chat.messages.at(-1)?.content.length ?? 0;

  useEffect(() => {
    bottomRef.current?.scrollIntoView({ block: "end", behavior: "smooth" });
  }, [chat.messages.length, lastMessageLength]);

  const allCalls = useMemo(
    () => chat.messages.flatMap((message) => message.toolCalls),
    [chat.messages],
  );

  const latestCalls = useMemo(() => {
    const last = chat.messages.at(-1);
    return last?.role === "assistant" ? last.toolCalls : [];
  }, [chat.messages]);

  function handleNew() {
    chat.reset();
    onSessionChange(null);
  }

  function handleSelect(id: string) {
    if (chat.streaming) return;
    onSessionChange(id);
  }

  return (
    <div className="flex min-h-0 flex-1">
      <div className="hidden w-64 shrink-0 border-r border-mist-deep md:block">
        <SessionList activeId={activeSession} onSelect={handleSelect} onNew={handleNew} />
      </div>

      <SchemaRail calls={latestCalls.length > 0 ? latestCalls : allCalls.slice(-1)} />

      <section className="flex min-w-0 flex-1 flex-col bg-mist">
        <div className="scroll-thin flex-1 overflow-y-auto px-4 py-6 sm:px-8">
          <div className="mx-auto max-w-2xl space-y-7">
            {chat.messages.length === 0 && !detail.isLoading && (
              <EmptyState onPick={(text) => void chat.send(text)} />
            )}

            {detail.isLoading && (
              <p className="font-mono text-[11px] text-neutral-500">memuat percakapan…</p>
            )}

            {chat.messages.map((message, index) => (
              <MessageBubble
                key={message.id}
                message={message}
                authorName={user?.name ?? "Anda"}
                streaming={chat.streaming && index === chat.messages.length - 1}
              />
            ))}

            {chat.error && (
              <p
                role="alert"
                className="border-l-2 border-signal bg-signal/5 px-3 py-2 text-[13px] text-signal"
              >
                {chat.error}
              </p>
            )}

            <div ref={bottomRef} />
          </div>
        </div>

        <Composer
          onSend={(text) => void chat.send(text)}
          onStop={chat.stop}
          streaming={chat.streaming}
          stage={chat.stage}
        />
      </section>
    </div>
  );
}
