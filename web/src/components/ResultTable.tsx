import { humanLabel, formatNumber } from "../lib/format";
import type { QueryData, ToolCall } from "../lib/types";

export function ResultTable({ data }: { data: QueryData }) {
  const rows = data.rows.slice(0, 12);
  const truncated = data.rows.length > rows.length;

  return (
    <figure className="sheet mt-3 overflow-hidden">
      <div className="flex items-center justify-between border-b border-mist-deep px-3 py-1.5">
        <figcaption className="eyebrow">bukti query</figcaption>
        <span className="font-mono text-[10px] text-neutral-500">
          {formatNumber(data.rows.length)} baris
        </span>
      </div>

      <div className="scroll-thin overflow-x-auto">
        <table className="w-full border-collapse font-mono text-[11px]">
          <thead>
            <tr className="bg-mist/60">
              {data.columns.map((column) => (
                <th
                  key={column}
                  scope="col"
                  className="whitespace-nowrap border-b border-mist-deep px-3 py-1.5 text-left font-500 text-neutral-600"
                >
                  {humanLabel(column)}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.map((row, rowIndex) => (
              <tr key={rowIndex} className="border-b border-mist-deep/60 last:border-0">
                {row.map((cell, cellIndex) => (
                  <td key={cellIndex} className="whitespace-nowrap px-3 py-1.5 text-ink">
                    {cell === null ? (
                      <span className="text-neutral-400">null</span>
                    ) : (
                      formatNumber(cell)
                    )}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>

      {truncated && (
        <p className="border-t border-mist-deep px-3 py-1.5 font-mono text-[10px] text-neutral-500">
          menampilkan {rows.length} dari {formatNumber(data.rows.length)} baris
        </p>
      )}
    </figure>
  );
}

const TOOL_LABELS: Record<string, string> = {
  list_schemas: "daftar skema",
  search_tables: "cari tabel",
  describe_table: "periksa kolom",
  run_sql: "jalankan query",
};

export function ToolStamps({ calls }: { calls: ToolCall[] }) {
  if (calls.length === 0) return null;

  return (
    <ul className="mt-3 flex flex-wrap gap-1.5">
      {calls.map((call) => {
        const label = TOOL_LABELS[call.name] ?? call.name;
        const statusClass =
          call.status === "running"
            ? "stamp stamp-running"
            : call.status === "error"
              ? "stamp stamp-error"
              : "stamp stamp-done";

        return (
          <li key={call.id} className={statusClass}>
            {label}
            {call.status === "running" ? "…" : ""}
          </li>
        );
      })}
    </ul>
  );
}
