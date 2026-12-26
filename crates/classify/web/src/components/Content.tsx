// A record's file: its picture, its text, or its name and size when nothing here draws it.
import { imageTarget, linkBase, readTarget } from "@grove/web-shared/links";
import { NewTabLink } from "@grove/web-shared/Markdown";
import { fileSize, PlainText, RecordText } from "@grove/web-shared/RecordText";
import { ErrorText } from "@grove/web-shared/ui/states";
import { useQuery } from "@tanstack/react-query";
import { useCallback, useState, type ReactNode } from "react";

import { contentQuery, frameUrl, imageUrl, thumbnailUrl, type Shown } from "../api";

/** A link in the text. One to another record shows as its words, as the review opens none but its own. */
function TextLink({ href, children }: { href: string; children?: ReactNode }) {
  const { kind } = readTarget(href, "");
  if (kind === "out" || kind === "anchor") return <NewTabLink href={href}>{children}</NewTabLink>;
  return (
    <span title="A link to another record" className="text-ink-soft underline decoration-dotted">
      {children}
    </span>
  );
}

function Text({ graph, content }: { graph: string; content: Shown & { shown: "text" } }) {
  const { path, folder } = content;
  const resolveImage = useCallback(
    (address: string) => {
      const target = imageTarget(address, linkBase(path, folder));
      return target && "path" in target ? imageUrl(graph, target.path, target.or) : undefined;
    },
    [graph, path, folder],
  );
  if (!content.blocks) return <PlainText text={content.text ?? ""} />;
  return (
    <RecordText
      parts={content.blocks}
      link={TextLink}
      resolveImage={resolveImage}
      frameUrl={(block) => frameUrl(graph, path, block)}
    />
  );
}

function NameAndSize({ name, size }: { name: string; size: number }) {
  return (
    <p className="rounded-lg bg-sunken p-4 text-sm">
      <span className="font-medium break-all">{name}</span> <span className="text-muted">{fileSize(size)}</span>
    </p>
  );
}

function Picture({ url, name, size }: { url: string; name: string; size: number }) {
  const [state, setState] = useState<"loading" | "shown" | "failed">("loading");
  if (state === "failed") return <NameAndSize name={name} size={size} />;
  return (
    <>
      {state === "loading" && <p className="text-sm text-muted">Reading the picture…</p>}
      <img
        src={url}
        alt={name}
        onLoad={() => setState("shown")}
        onError={() => setState("failed")}
        className="max-h-[65dvh] max-w-full self-start rounded-lg border border-line object-contain"
      />
    </>
  );
}

export function Content({ graph, path, revision }: { graph: string; path: string; revision: string }) {
  const { data, error } = useQuery(contentQuery(graph, path, revision));
  if (error && !data) return <ErrorText error={error} />;
  if (!data) return <p className="text-sm text-muted">Reading…</p>;
  switch (data.shown) {
    case "folder":
      return (
        <p className="rounded-lg bg-sunken p-4 text-sm text-muted">
          A folder with {data.holds} {data.holds === 1 ? "record" : "records"}
        </p>
      );
    case "text":
      return <Text graph={graph} content={data} />;
    case "image":
      return <Picture url={imageUrl(graph, path)} name={data.name} size={data.size} />;
    case "thumbnail":
      return <Picture url={thumbnailUrl(graph, path)} name={data.name} size={data.size} />;
    case "file":
      return <NameAndSize name={data.name} size={data.size} />;
  }
}
