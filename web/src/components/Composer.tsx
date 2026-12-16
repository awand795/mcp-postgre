import { useEffect, useRef, useState } from "react";

interface Props {
  onSend: (text: string) => void;
  onStop: () => void;
  streaming: boolean;
  stage: string | null;
}

/** Kalimat pemicu singkat — ditulis seperti orang bertanya, bukan seperti label fitur. */
export const STARTERS = [
  "Penjualan bulan lalu per cabang",
  "Produk paling laku tahun ini",
  "Pelanggan dengan piutang terbesar",
  "Tren penjualan enam bulan terakhir",
];

export function Composer({ onSend, onStop, streaming, stage }: Props) {
  const [value, setValue] = useState("");
  const areaRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const area = areaRef.current;
    if (!area) return;
    area.style.height = "auto";
    area.style.height = `${Math.min(area.scrollHeight, 200)}px`;
  }, [value]);

  function submit() {
    if (streaming || !value.trim()) return;
    onSend(value);
    setValue("");
  }

  return (
    <div className="px-4 pb-4 sm:px-6">
      <div className="mx-auto w-full max-w-3xl">
        {stage && streaming && (
          <p className="mb-2 flex items-center gap-2 pl-1 text-[0.8125rem] text-muted" aria-live="polite">
            <span className="flex gap-1">
              <span className="typing-dot" />
              <span className="typing-dot" />
              <span className="typing-dot" />
            </span>
            {stage}
          </p>
        )}

        <div className="flex items-end gap-2 rounded-[1.6rem] border border-line bg-surface px-2 py-2 shadow-[0_1px_2px_rgba(26,32,28,0.04)] transition-shadow focus-within:border-accent/50 focus-within:shadow-[0_2px_12px_rgba(31,111,79,0.1)]">
          <label htmlFor="composer" className="sr-only">
            Tulis pertanyaan
          </label>
          <textarea
            id="composer"
            ref={areaRef}
            rows={1}
            value={value}
            onChange={(event) => setValue(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === "Enter" && !event.shiftKey) {
                event.preventDefault();
                submit();
              }
            }}
            placeholder="Tanya apa saja tentang data Anda"
            className="composer-input max-h-50 px-2.5 py-2 text-[0.9375rem] placeholder:text-faint"
          />

          {streaming ? (
            <button
              type="button"
              onClick={onStop}
              aria-label="Hentikan jawaban"
              title="Hentikan"
              className="mb-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-ink text-white transition-opacity hover:opacity-85"
            >
              <span className="block h-2.5 w-2.5 rounded-[2px] bg-current" />
            </button>
          ) : (
            <button
              type="button"
              onClick={submit}
              disabled={!value.trim()}
              aria-label="Kirim pertanyaan"
              title="Kirim"
              className="mb-0.5 flex h-9 w-9 shrink-0 items-center justify-center rounded-full bg-accent text-white transition-colors hover:bg-accent-deep disabled:bg-line disabled:text-faint"
            >
              <svg viewBox="0 0 20 20" fill="none" aria-hidden="true" className="h-4 w-4">
                <path
                  d="M10 15.5V4.5M10 4.5 5 9.5M10 4.5l5 5"
                  stroke="currentColor"
                  strokeWidth="1.9"
                  strokeLinecap="round"
                  strokeLinejoin="round"
                />
              </svg>
            </button>
          )}
        </div>

        <p className="mt-2 text-center text-[0.6875rem] text-faint">
          darkotech AI dapat keliru. Periksa angka penting sebelum mengambil keputusan.
        </p>
      </div>
    </div>
  );
}
