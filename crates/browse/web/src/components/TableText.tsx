// A CSV or TSV file as a table.
import { linkClass } from "@grove/web-shared/ui/text";
import { PlainText } from "@grove/web-shared/RecordText";
import Papa from "papaparse";
import { useMemo, useState } from "react";

/** The media types shown as tables, and what separates their cells; "" is found out from the text, as a CSV file may
 * use semicolons. */
const SEPARATORS: Record<string, string> = { "text/csv": "", "text/tab-separated-values": "\t" };

export const isTable = (mediaType: string | undefined) => mediaType !== undefined && mediaType in SEPARATORS;

/** How many rows show at first, and how many more each time: every row of a long file at once would hold up the page. */
const STEP = 500;

/** A number as files write it, with its sign, separators, currency or percent. */
const NUMBER = /^[-+(]?\s*[$€£]?\s*[-+]?\d[\d\s.,']*\s*[%$€£]?\)?$/;

/** The rows of `text`, and which columns hold only numbers. `null` when it doesn't read as a table. */
function readTable(text: string, separator: string) {
  const { data, errors } = Papa.parse<string[]>(text, { delimiter: separator, skipEmptyLines: "greedy" });
  const [head, ...rows] = data;
  if (!head || errors.some((error) => error.type === "Quotes")) return null;
  // A row may be longer than the first.
  const width = data.reduce((most, row) => Math.max(most, row.length), 0);
  const columns = Array.from({ length: width }, (_, at) => {
    const cells = rows.map((row) => row[at]?.trim() ?? "").filter((cell) => cell !== "");
    return { name: head[at] ?? "", numeric: cells.length > 0 && cells.every((cell) => NUMBER.test(cell)) };
  });
  return { columns, rows };
}

export function TableText({ text, mediaType }: { text: string; mediaType: string }) {
  const table = useMemo(() => readTable(text, SEPARATORS[mediaType] ?? ""), [text, mediaType]);
  const [most, setMost] = useState(STEP);
  if (!table) return <PlainText text={text} />;
  const { columns, rows } = table;
  const left = rows.length - most;
  return (
    <div className="flex flex-col gap-2">
      {/* Focusable, so that the arrow keys scroll it. */}
      <div
        role="region"
        aria-label="Table"
        tabIndex={0}
        className="max-h-[80dvh] w-fit max-w-full overflow-auto rounded-xl border border-line bg-surface"
      >
        {/* Not collapsed: a collapsed border scrolls away from under the header. */}
        <table className="border-separate border-spacing-0 text-[13px]">
          <thead>
            <tr>
              {columns.map((column, at) => (
                <th
                  key={at}
                  scope="col"
                  className={`sticky top-0 border-b border-line-strong bg-sunken px-3 py-2 font-semibold whitespace-nowrap ${column.numeric ? "text-right" : "text-left"}`}
                >
                  {column.name}
                </th>
              ))}
            </tr>
          </thead>
          <tbody>
            {rows.slice(0, most).map((row, index) => (
              <tr key={index} className="hover:bg-sunken [&:not(:first-child)>td]:border-t">
                {columns.map((column, at) => (
                  <td
                    key={at}
                    className={`border-line px-3 py-1.5 align-top ${column.numeric ? "text-right whitespace-nowrap tabular-nums" : "max-w-md min-w-16 break-words"}`}
                  >
                    {row[at]}
                  </td>
                ))}
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="flex flex-wrap gap-x-2 text-sm text-muted">
        {left > 0 ? `${most.toLocaleString("en")} of ` : ""}
        {rows.length === 1 ? "1 row" : `${rows.length.toLocaleString("en")} rows`}
        {left > 0 && (
          <button
            type="button"
            onClick={() => setMost(most + STEP)}
            className={`cursor-pointer pointer-coarse:min-h-11 ${linkClass}`}
          >
            Show {Math.min(left, STEP)} more
          </button>
        )}
      </p>
    </div>
  );
}
