import { useState } from "react";
import { download } from "../lib/api";
import { humanLabel, formatNumber, formatRupiah } from "../lib/format";
import { useToast } from "./ToastProvider";
import type { QueryData } from "../lib/types";

const PAGE = 8;

export function ResultTable({ data, label }: { data: QueryData; label?: string }) {
  const [expanded, setExpanded] = useState(false);
  const [busy, setBusy] = useState<"excel" | "pdf" | null>(null);
  const toast = useToast();

  const rows = expanded ? data.rows : data.rows.slice(0, PAGE);
  const hidden = data.rows.length - rows.length;

  // Kolom uang diformat sebagai Rupiah; kolom angka lain tetap angka biasa.
  const money = new Set(
    (data.currency_columns ?? []).map((column) => column.toLowerCase()),
  );

  // Isi unduhan memakai judul kolom yang sudah ramah dibaca.
  const save = async (format: "excel" | "pdf") => {
    setBusy(format);
    try {
      await download(
        `/chat/export/${format}`,
        {
          headers: data.columns.map((column) => humanLabel(column)),
          rows: data.rows,
          title: label ?? "Rincian data",
          currency_columns: data.currency_columns ?? [],
          filename: `rincian-data.${format === "excel" ? "xlsx" : "pdf"}`,
        },
        `rincian-data.${format === "excel" ? "xlsx" : "pdf"}`,
      );
    } catch (error) {
      toast.push((error as Error).message, "error");
    } finally {
      setBusy(null);
    }
  };

  return (
    <figure className="mt-3 overflow-hidden rounded-xl border border-line bg-surface">
      <div className="flex flex-wrap items-center justify-between gap-2 border-b border-line px-3.5 py-2">
        <figcaption className="text-[0.8125rem] font-semibold text-ink-soft">
          {label ?? "Rincian data"}
        </figcaption>
        <div className="flex items-center gap-3">
          <span className="text-[0.6875rem] text-faint">
            {formatNumber(data.rows.length)} baris
          </span>
          <button
            type="button"
            onClick={() => save("excel")}
            disabled={busy !== null}
            className="text-[0.75rem] font-medium text-accent transition-colors hover:underline disabled:opacity-50"
          >
            {busy === "excel" ? "Menyiapkan…" : "Unduh Excel"}
          </button>
          <button
            type="button"
            onClick={() => save("pdf")}
            disabled={busy !== null}
            className="text-[0.75rem] font-medium text-accent transition-colors hover:underline disabled:opacity-50"
          >
            {busy === "pdf" ? "Menyiapkan…" : "Unduh PDF"}
          </button>
        </div>
      </div>

      <div className="scroll-thin overflow-x-auto">
        <table className="w-full border-collapse text-[0.8125rem]">
          <thead>
            <tr className="bg-canvas-deep/60">
              {data.columns.map((column) => (
                <th
                  key={column}
                  scope="col"
                  className="border-b border-line px-3.5 py-2 text-left font-semibold whitespace-nowrap text-ink-soft"
                >
                  {humanLabel(column)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, rowIndex) => (
              <tr key={rowIndex} className="border-b border-line/60 last:border-0 hover:bg-canvas/70">
                {row.map((cell, cellIndex) => {
                  const column = data.columns[cellIndex] ?? "";
                  const isMoney = money.has(column.toLowerCase());
                  const numeric = typeof cell === "number";
                  return (
                    <td
                      key={cellIndex}
                      className={`px-3.5 py-2 whitespace-nowrap text-ink ${
                        numeric ? "text-right" : ""
                      }`}
                    >
                      {cell === null || cell === "" ? (
                        <span className="text-faint">—</span>
                      ) : isMoney ? (
                        formatRupiah(cell)
                      ) : (
                        formatNumber(cell)
                      )}
                    </td>
                  );
                })}
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {hidden > 0 && (
        <button
          type="button"
          onClick={() => setExpanded(true)}
          className="w-full border-t border-line px-3.5 py-2 text-left text-[0.8125rem] font-medium text-accent transition-colors hover:bg-accent-soft/50"
        >
          Tampilkan {formatNumber(hidden)} baris lainnya
        </button>
      )}
    </figure>
  );
}
