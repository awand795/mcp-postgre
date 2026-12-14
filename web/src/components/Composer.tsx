import { useEffect, useRef, useState } from "react";

interface Props {
  onSend: (text: string) => void;
  onStop: () => void;
  streaming: boolean;
  stage: string | null;
}

const HINTS = [
  "Penjualan per cabang bulan lalu",
  "Top 10 produk paling laku",
  "Tren transaksi 6 bulan terakhir",
  "Pelanggan dengan piutang terbesar",
];

export function Composer({ onSend, onStop, streaming, stage }: Props) {
  const [value, setValue] = useState("");
  const areaRef = useRef<HTMLTextAreaElement>(null);

  useEffect(() => {
    const area = areaRef.current;
    if (!area) return;
    area.style.height = "auto";
    area.style.height = `${Math.min(area.scrollHeight, 168)}px`;
  }, [value]);

  function submit() {
    if (streaming || !value.trim()) return;
    onSend(value);
    setValue("");
  }

  return (
    <div className="border-t border-mist-deep bg-white px-4 py-3 sm:px-6">
      {stage && (
        <p className="mb-2 flex items-center gap-2 font-mono text-[10px] tracking-wide text-steel uppercase">
          <span className="h-1.5 w-1.5 animate-pulse rounded-full bg-steel" />
          {stage}
        </p>
      )}

      <div className="flex items-end gap-2 border border-mist-deep bg-mist/40 px-3 py-2 focus-within:border-steel">
        <label htmlFor="composer" className="sr-only">
          Tulis pertanyaan
        </label>
        <textarea
          id="composer"
          ref={areaRef}
          rows={1}
          value={value}
          disabled={streaming}
          onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) => {
            if (event.key === "Enter" && !event.shiftKey) {
              event.preventDefault();
              submit();
            }
          }}
          placeholder={streaming ? "Menunggu jawaban selesai…" : "Tanya apa saja tentang data Anda"}
          className="composer-input max-h-42 text-[14.5px] placeholder:text-neutral-400 disabled:opacity-60"
        />

        {streaming ? (
          <button
            type="button"
            onClick={onStop}
            className="shrink-0 border border-signal px-3 py-1.5 font-mono text-[11px] tracking-wide text-signal uppercase transition-colors hover:bg-signal hover:text-white"
          >
            Hentikan
          </button>
        ) : (
          <button
            type="button"
            onClick={submit}
            disabled={!value.trim()}
            className="shrink-0 bg-ink px-3.5 py-1.5 font-mono text-[11px] tracking-wide text-white uppercase transition-colors hover:bg-ink-soft disabled:cursor-not-allowed disabled:bg-neutral-300"
          >
            Kirim
          </button>
        )}
      </div>

      <div className="mt-2 flex flex-wrap items-center gap-x-4 gap-y-1 font-mono text-[10px] text-neutral-500">
        <span>
          <kbd className="border border-mist-deep bg-white px-1">Enter</kbd> kirim ·{" "}
          <kbd className="border border-mist-deep bg-white px-1">Shift + Enter</kbd> baris baru
        </span>
        {value.length === 0 && (
          <span className="hidden gap-2 sm:flex">
            {HINTS.slice(0, 2).map((hint) => (
              <button
                key={hint}
                type="button"
                onClick={() => setValue(hint)}
                className="underline decoration-dotted underline-offset-2 hover:text-ink"
              >
                {hint}
              </button>
            ))}
          </span>
        )}
      </div>
    </div>
  );
}
