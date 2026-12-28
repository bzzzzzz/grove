// A record's text, as the reader and the review show it.
import { useMemo } from "react";

import { HtmlFrame } from "./HtmlFrame";
import { withWikilinks } from "./links";
import { Markdown, type ImageResolver, type MarkdownLink } from "./Markdown";
import { MermaidDiagram } from "./MermaidDiagram";

/**
 * A part of a Markdown text, as the server splits it at its top-level `mermaid` and `html` fenced blocks
 * (crates/local/src/blocks.rs). An `html` block's `block` is its number among the text's, which the frames endpoint
 * serves it by, so the app never numbers blocks itself; `tooLarge` when it holds more than that endpoint serves.
 */
export type TextPart =
  | { kind: "markdown"; text: string }
  | { kind: "mermaid"; text: string }
  | { kind: "html"; text: string; block: number; tooLarge: boolean };

/** What shows above an `html` block's frame. */
const FRAME_NOTICE = "HTML from this note, shown in a sandbox.";

interface Shown {
  /** How a link in the text shows, given `#wikilink:<target>` for a wikilink. */
  link: MarkdownLink;
  resolveImage: ImageResolver;
  /** The address of the text's `block`th `html` block, served to frames only. */
  frameUrl: (block: number) => string;
}

/**
 * One part of a Markdown text: Markdown with its links and wikilinks, a Mermaid diagram drawn in its frame, or an
 * `html` block live in a sandboxed frame from the frames endpoint. A block too large for that shows as its code.
 */
function Part({ part, link, resolveImage, frameUrl }: { part: TextPart } & Shown) {
  const markdown = useMemo(() => (part.kind === "markdown" ? withWikilinks(part.text) : ""), [part]);
  if (part.kind === "mermaid") return <MermaidDiagram text={part.text} />;
  if (part.kind === "html" && !part.tooLarge) {
    // Another frame for another text: its address is the same, and the old one would stay.
    return <HtmlFrame key={part.text} text={part.text} address={frameUrl(part.block)} notice={FRAME_NOTICE} />;
  }
  if (part.kind === "html") {
    return (
      <div className="flex flex-col gap-1">
        <p className="text-sm text-muted">This HTML block holds more than 256 KB, so it shows as its code.</p>
        <Markdown text={part.text} variant="document" />
      </div>
    );
  }
  return <Markdown text={markdown} variant="document" link={link} resolveImage={resolveImage} />;
}

/** A Markdown text by its parts. Pass `link` and `resolveImage` as stable values, as `Markdown` asks. */
export function RecordText({ parts, ...shown }: { parts: TextPart[] } & Shown) {
  return (
    <div className="flex flex-col gap-2">
      {parts.map((part, index) => (
        <Part key={index} part={part} {...shown} />
      ))}
    </div>
  );
}

/** Any other text, as code. */
export function PlainText({ text }: { text: string }) {
  return (
    <pre className="overflow-x-auto rounded-lg bg-sunken p-2 font-mono text-[13px]">
      <code>{text}</code>
    </pre>
  );
}

/** A file's size, for a person. */
export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`;
  const units = ["KB", "MB", "GB"];
  let value = bytes / 1024;
  let unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return `${value.toFixed(value < 10 ? 1 : 0)} ${units[unit]}`;
}
