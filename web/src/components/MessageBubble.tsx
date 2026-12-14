import { formatTime, humanLabel, initials } from "../lib/format";
import type { ChatMessage } from "../lib/types";
import { ResultTable, ToolStamps } from "./ResultTable";

function Inline({ text }: { text: string }) {
  // Tebalkan **...** dan buang penanda lain agar tidak tampil sebagai karakter mentah.
  const parts = text.split(/(\*\*[^*]+\*\*)/g).filter((part) => part !== "");

  return (
    <>
      {parts.map((part, index) =>
        part.startsWith("**") && part.endsWith("**") ? (
          <strong key={index} className="font-600">
            {part.slice(2, -2)}
          </strong>
        ) : (
          <span key={index}>{part.replace(/`/g, "")}</span>
        ),
      )}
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
    <div className="sheet scroll-thin mt-3 overflow-x-auto">
      <table className="w-full border-collapse font-mono text-[11px]">
        <thead>
          <tr className="bg-mist/60">
            {header.map((cell, index) => (
              <th
                key={index}
                scope="col"
                className="whitespace-nowrap border-b border-mist-deep px-3 py-1.5 text-left font-500 text-neutral-600"
              >
                {humanLabel(cell)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {body.map((line, rowIndex) => (
            <tr key={rowIndex} className="border-b border-mist-deep/60 last:border-0">
              {splitCells(line).map((cell, cellIndex) => (
                <td key={cellIndex} className="whitespace-nowrap px-3 py-1.5 text-ink">
                  {cell === "" || cell.toLowerCase() === "null" ? (
                    <span className="text-neutral-400">null</span>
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
  // Render baris demi baris agar paragraf, daftar, dan tabel tetap terbaca tanpa parser markdown berat.
  const blocks = content.split(/\n{2,}/).filter((block) => block.trim());

  return (
    <>
      {blocks.map((block, index) => {
        const lines = block.split("\n").filter((line) => line.trim() !== "");

        // Tabel markdown: setiap baris diawali dan diakhiri pipa.
        if (lines.length >= 2 && lines.every((line) => line.trim().startsWith("|"))) {
          return <MarkdownTable key={index} lines={lines} />;
        }

        const isList = lines.every((line) => /^\s*([-*]|\d+\.)\s+/.test(line));

        if (isList) {
          return (
            <ul key={index} className="mt-2 space-y-1 pl-4">
              {lines.map((line, lineIndex) => (
                <li key={lineIndex} className="list-disc text-[14.5px] leading-relaxed">
                  <Inline text={line.replace(/^\s*([-*]|\d+\.)\s+/, "")} />
                </li>
              ))}
            </ul>
          );
        }

        return (
          <p key={index} className="mt-2 text-[14.5px] leading-[1.65] whitespace-pre-wrap first:mt-0">
            <Inline text={block} />
          </p>
        );
      })}
    </>
  );
}

export function MessageBubble({
  message,
  authorName,
  streaming,
}: {
  message: ChatMessage;
  authorName: string;
  streaming: boolean;
}) {
  const isUser = message.role === "user";

  if (isUser) {
    return (
      <article className="flex gap-3">
        <div
          className="mt-0.5 flex h-7 w-7 shrink-0 items-center justify-center bg-ink font-mono text-[10px] text-mist"
          aria-hidden="true"
        >
          {initials(authorName)}
        </div>
        <div className="min-w-0 flex-1">
          <div className="flex items-baseline gap-2">
            <span className="text-[13px] font-600 text-ink">{authorName}</span>
            <span className="font-mono text-[10px] text-neutral-400">
              {formatTime(message.createdAt)}
            </span>
          </div>
          <p className="mt-1 text-[14.5px] leading-[1.65] whitespace-pre-wrap text-ink">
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
    <article className="border-l-2 border-brass/35 pl-4">
      <div className="flex items-baseline gap-2">
        <span className="eyebrow text-brass">darkoai</span>
        <span className="font-mono text-[10px] text-neutral-400">
          {formatTime(message.createdAt)}
        </span>
      </div>

      <div className="mt-2 text-ink">
        {message.content ? (
          <TextBlock content={message.content} />
        ) : streaming ? (
          <p className="caret text-sm text-neutral-500">menyusun jawaban</p>
        ) : null}
      </div>

      <ToolStamps calls={message.toolCalls} />

      {queryResults.map((result, index) => (
        <ResultTable key={index} data={result.data as never} />
      ))}
    </article>
  );
}
