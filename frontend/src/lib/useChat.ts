import { useCallback, useRef, useState } from "react";
import { apiStream } from "../lib/api";
import { readSse } from "../lib/sse";
import type { ChatMessage, ToolCall } from "../lib/types";

let counter = 0;
const nextId = () => `m${++counter}`;

/**
 * Status internal server diterjemahkan ke kalimat yang dimengerti pemakai.
 * Nama tool, SQL, dan istilah teknis tidak pernah tampil di layar.
 */
const STAGE_LABELS: Record<string, string> = {
  running: "Mencari datanya…",
  success: "Menyusun jawaban…",
  error: "Menyesuaikan cara pengambilan data…",
};

export function useChat() {
  const [messages, setMessages] = useState<ChatMessage[]>([]);
  const [streaming, setStreaming] = useState(false);
  const [stage, setStage] = useState<string | null>(null);
  const [sessionId, setSessionId] = useState<string | null>(null);
  const [error, setError] = useState<string | null>(null);
  const abortRef = useRef<AbortController | null>(null);

  const reset = useCallback(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setMessages([]);
    setSessionId(null);
    setStreaming(false);
    setStage(null);
    setError(null);
  }, []);

  const hydrate = useCallback((id: string, history: ChatMessage[]) => {
    setSessionId(id);
    setMessages(history);
    setError(null);
  }, []);

  /**
   * Muat riwayat hanya saat tidak ada stream berjalan, supaya pesan yang sedang
   * ditulis model tidak tertimpa hasil query detail sesi.
   */
  const hydrateIfIdle = useCallback(
    (id: string, history: ChatMessage[]) => {
      if (abortRef.current) return;
      hydrate(id, history);
    },
    [hydrate],
  );

  const stop = useCallback(() => {
    abortRef.current?.abort();
    abortRef.current = null;
    setStreaming(false);
    setStage(null);
  }, []);

  const send = useCallback(
    async (text: string, modelId?: number | null) => {
      const trimmed = text.trim();
      if (!trimmed || streaming) return;

      setError(null);
      const userMessage: ChatMessage = {
        id: nextId(),
        role: "user",
        content: trimmed,
        toolCalls: [],
        toolResults: [],
        createdAt: new Date().toISOString(),
      };

      const assistantId = nextId();
      const assistantMessage: ChatMessage = {
        id: assistantId,
        role: "assistant",
        content: "",
        toolCalls: [],
        toolResults: [],
        createdAt: new Date().toISOString(),
      };

      setMessages((current) => [...current, userMessage, assistantMessage]);
      setStreaming(true);
      setStage("Membaca pertanyaan Anda…");

      const controller = new AbortController();
      abortRef.current = controller;

      const patchAssistant = (patch: (message: ChatMessage) => ChatMessage) => {
        setMessages((current) =>
          current.map((message) => (message.id === assistantId ? patch(message) : message)),
        );
      };

      try {
        const response = await apiStream(
          "/chat/send",
          {
            message: trimmed,
            chat_session_id: sessionId ? Number(sessionId) : null,
            model_id: modelId ?? null,
          },
          controller.signal,
        );

        for await (const event of readSse(response, controller.signal)) {
          if (typeof event.chat_session_id === "string") {
            setSessionId(event.chat_session_id);
          }

          if (event.status === "thinking") {
            setStage("Menyiapkan jawaban…");
          }

          if (typeof event.chunk === "string" && event.chunk.length > 0) {
            setStage(null);
            const chunk = event.chunk;
            patchAssistant((message) => ({ ...message, content: message.content + chunk }));
          }

          if (event.tool_call && typeof event.tool_call === "object") {
            const call = event.tool_call as unknown as ToolCall;
            setStage(STAGE_LABELS[call.status] ?? "Memproses…");

            patchAssistant((message) => {
              const existing = message.toolCalls.findIndex((item) => item.id === call.id);
              const toolCalls =
                existing >= 0
                  ? message.toolCalls.map((item) =>
                      item.id === call.id ? { ...item, ...call } : item,
                    )
                  : [...message.toolCalls, call];

              // Bukti hasil tool datang pada frame yang sama; simpan sekali per tool call.
              const toolResults =
                call.status === "success" && call.result
                  ? [...message.toolResults, call.result]
                  : message.toolResults;

              return { ...message, toolCalls, toolResults };
            });
          }

          if (event.done === true) break;
        }
      } catch (err) {
        if ((err as Error).name === "AbortError") {
          // dihentikan pengguna, bukan kegagalan
        } else {
          const message =
            err instanceof Error ? err.message : "Koneksi ke server terputus.";
          setError(message);
          patchAssistant((current) => ({
            ...current,
            content: current.content || `Tidak bisa menyelesaikan permintaan. ${message}`,
          }));
        }
      } finally {
        abortRef.current = null;
        setStreaming(false);
        setStage(null);
      }
    },
    [sessionId, streaming],
  );

  return {
    messages,
    streaming,
    stage,
    sessionId,
    error,
    send,
    stop,
    reset,
    hydrate: hydrateIfIdle,
  };
}
