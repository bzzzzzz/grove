import { HtmlFrame } from "@grove/web-shared/HtmlFrame";
import { Markdown, type ImageResolver } from "@grove/web-shared/Markdown";
import { MermaidDiagram } from "@grove/web-shared/MermaidDiagram";
import type { ReactNode } from "react";

import type { DocumentBlock } from "../api/schema";

/** A block: raw HTML as the text it is, a Mermaid diagram or an HTML block drawn, anything else as Markdown. */
export function Block({
  block,
  images,
  frames,
}: {
  block: DocumentBlock;
  images: ImageResolver;
  frames: (key: string) => { address: string; page: string; notice: ReactNode };
}) {
  if (block.kind === "mermaid") return <MermaidDiagram text={block.text} />;
  if (block.kind === "frame") return <HtmlFrame text={block.text} {...frames(block.key)} />;
  if (block.kind === "html") {
    return (
      <pre className="overflow-x-auto rounded-lg bg-sunken p-2 font-mono text-[13px] whitespace-pre-wrap">
        {block.text}
      </pre>
    );
  }
  return <Markdown text={block.text} variant="document" resolveImage={images} />;
}
