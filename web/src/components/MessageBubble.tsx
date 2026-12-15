import { formatTime, humanLabel } from "../lib/format";
import type { ChatMessage } from "../lib/types";
import { ResultTable } from "./ResultTable";

/** Menebalkan **...** dan membuang penanda lain agar tidak tampil sebagai karakter mentah. */
function Inline({ text }: { text: string }) {
  const parts = text.split(/(\*\*[^*]+\*\*|`[^`]+`)/g).filter((part) => part !== "");

  return (
    <>
      {parts.map((part, index) => {
        if (part.startsWith("**") && part.endsWith("**")) {
          return (
            <strong key={index} className="font-semibold text-ink">
              {part.slice(2, -2)}
            </strong>
          );
        }
        if (part.startsWith("`") && part.endsWith("`")) {
          return (
            <code
              key={index}
              className="rounded bg-canvas-deep px-1 py-0.5 font-mono text-[0.85em] text-ink-soft"
            >
              {part.slice(1, -1)}
            </code>
          );
        }
        return <span key={index}>{part}</span>;
      })}
    </>
  );
}

function splitCells(line: string): string[] {
  return line
    .trim()
    .replace(/^\||\|$/g, "")
    .split("|")
    .map((cell) => cell.trim());
}

function MarkdownTable({ lines }: { lines: string[] }) {
  const [head, ...rest] = lines;
  // Baris pemisah (|---|---|) bukan data.
  const body = rest.filter((line) => !/^\|?[\s:|-]+\|$/.test(line.trim()));
  const header = splitCells(head);

  return (
    <div className="scroll-thin mt-3 overflow-x-auto rounded-xl border border-line">
      <table className="w-full border-collapse text-[0.8125rem]">
        <thead>
          <tr className="bg-canvas-deep/70">
            {header.map((cell, index) => (
              <th
                key={index}
                scope="col"
                className="border-b border-line px-3 py-2 text-left font-semibold whitespace-nowrap text-ink-soft"
              >
                {humanLabel(cell)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {body.map((line, rowIndex) => (
            <tr key={rowIndex} className="border-b border-line/60 last:border-0">
              {splitCells(line).map((cell, cellIndex) => (
                <td key={cellIndex} className="px-3 py-2 whitespace-nowrap text-ink">
                  {cell === "" || cell.toLowerCase() === "null" ? (
                    <span className="text-faint">—</span>
                  ) : (
                    cell
                  )}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function TextBlock({ content }: { content: string }) {
  // Baris demi baris agar paragraf, daftar, dan tabel tetap terbaca tanpa parser markdown berat.
  const blocks = content.split(/\n{2,}/).filter((block) => block.trim());

  return (
    <>
      {blocks.map((block, index) => {
        const lines = block.split("\n").filter((line) => line.trim() !== "");

        if (lines.length >= 2 && lines.every((line) => line.trim().startsWith("|"))) {
          return <MarkdownTable key={index} lines={lines} />;
        }

        const isList = lines.every((line) => /^\s*([-*]|\d+\.)\s+/.test(line));

        if (isList) {
          const ordered = /^\s*\d+\./.test(lines[0]);
          const ListTag = ordered ? "ol" : "ul";
          return (
            <ListTag
              key={index}
              className={`mt-2.5 space-y-1.5 pl-5 text-[0.9375rem] leading-[1.7] ${
                ordered ? "list-decimal" : "list-disc"
              }`}
            >
              {lines.map((line, lineIndex) => (
                <li key={lineIndex}>
                  <Inline text={line.replace(/^\s*([-*]|\d+\.)\s+/, "")} />
                </li>
              ))}
            </ListTag>
          );
        }

        const isHeading = /^#{1,4}\s+/.test(lines[0]);

        if (isHeading && lines.length === 1) {
          return (
            <h3 key={index} className="mt-4 text-[0.9375rem] font-semibold text-ink first:mt-0">
              <Inline text={lines[0].replace(/^#{1,4}\s+/, "")} />
            </h3>
          );
        }

        return (
          <p key={index} className="mt-2.5 text-[0.9375rem] leading-[1.7] whitespace-pre-wrap first:mt-0">
            <Inline text={block} />
          </p>
        );
      })}
    </>
  );
}

export function MessageBubble({
  message,
  streaming,
}: {
  message: ChatMessage;
  streaming: boolean;
}) {
  const isUser = message.role === "user";

  if (isUser) {
    return (
      <article className="flex justify-end">
        <div className="max-w-[85%] rounded-[1.15rem] rounded-br-md bg-canvas-deep px-4 py-2.5">
          <p className="text-[0.9375rem] leading-[1.65] whitespace-pre-wrap text-ink">
            {message.content}
          </p>
        </div>
      </article>
    );
  }

  const queryResults = message.toolResults.filter(
    (result) =>
      typeof result.data === "object" &&
      result.data !== null &&
      Array.isArray((result.data as { columns?: unknown }).columns) &&
      Array.isArray((result.data as { rows?: unknown }).rows),
  );

  return (
    <article>
      <div className="flex items-center gap-2">
        <span className="flex h-6 w-6 items-center justify-center rounded-full bg-accent-soft text-[0.6875rem] font-bold text-accent-deep">
          D
        </span>
        <span className="text-[0.8125rem] font-semibold text-ink">DarkoAI</span>
        <span className="text-[0.6875rem] text-faint">{formatTime(message.createdAt)}</span>
      </div>

      <div className="mt-2 text-ink">
        {message.content ? (
          <TextBlock content={message.content} />
        ) : streaming ? (
          <p className="flex items-center gap-1.5 py-1" aria-label="Sedang menyusun jawaban">
            <span className="typing-dot" />
            <span className="typing-dot" />
            <span className="typing-dot" />
          </p>
        ) : null}
      </div>

      {queryResults.map((result, index) => (
        <ResultTable
          key={index}
          data={{
            ...(result.data as { columns: string[]; rows: (string | number | null)[][] }),
            // Metadata uang biasanya menempel di hasil tool, bukan di dalam datanya.
            currency_columns: result.currency_columns ?? [],
          }}
          label={result.label}
        />
      ))}
    </article>
  );
}
