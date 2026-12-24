import { memo, useMemo, type ComponentType, type ReactNode } from "react";
import ReactMarkdown, { defaultUrlTransform, type Components } from "react-markdown";
import remarkBreaks from "remark-breaks";
import remarkGfm from "remark-gfm";

/** How a link in text written by people and agents looks. */
export const linkClass = "text-accent-ink underline";

/**
 * A link in the text, given only a safe, non-empty address: one the URL transform kept. `Markdown`'s `link` sets how
 * it opens.
 */
export type MarkdownLink = ComponentType<{ href: string; children?: ReactNode }>;

/**
 * Where an image in the text loads from, given its address as written: a URL to load it from, or `undefined` to leave
 * it unloaded. Only the caller knows which images are its own; every other address reads as a link.
 */
export type ImageResolver = (address: string) => string | undefined;

/**
 * The default link: an in-page anchor, such as a footnote's, moves in place; every other link opens a tab, so the app
 * stays open.
 */
export function NewTabLink({ href, children }: { href: string; children?: ReactNode }) {
  const inPage = href.startsWith("#");
  return (
    <a href={href} {...(inPage ? {} : { target: "_blank", rel: "noopener noreferrer" })} className={linkClass}>
      {children}
    </a>
  );
}

/**
 * Text written by other people is shown here, never run: raw HTML is skipped (`skipHtml`, and no `rehype-raw`),
 * react-markdown's default URL transform stays on so a `javascript:` link is dropped, and an image is never loaded from
 * a remote address, which would tell its host who read the text. It reads as a link to the image instead. The one
 * image that loads is one whose address the caller's `resolveImage` turns into a URL (in Upheap, a document's own
 * `image:<sha256>`, from the item's images endpoint, on the document page).
 */
/** An image as a link to it, never loaded. An address the transform dropped (an unsafe one) reads as its alt. */
function LinkedImage({ src, alt }: { src?: string | Blob; alt?: string }) {
  return typeof src === "string" && src !== "" ? (
    <a href={src} target="_blank" rel="noopener noreferrer" className={linkClass}>
      {alt || src}
    </a>
  ) : (
    <>{alt}</>
  );
}

const baseComponents: Components = {
  ul: ({ className, children }) => (
    <ul className={className?.includes("contains-task-list") ? "flex flex-col gap-0.5" : "list-disc pl-5"}>
      {children}
    </ul>
  ),
  ol: ({ children }) => <ol className="list-decimal pl-5">{children}</ol>,
  input: ({ checked }) => <input type="checkbox" checked={checked ?? false} disabled readOnly className="mr-1.5" />,
  blockquote: ({ children }) => (
    <blockquote className="flex flex-col gap-2 border-l-2 border-line-strong pl-3 text-ink-soft">{children}</blockquote>
  ),
  hr: () => <hr className="border-line" />,
  pre: ({ children }) => (
    <pre className="overflow-x-auto rounded-lg bg-sunken p-2 font-mono text-[13px] [&>code]:bg-transparent [&>code]:p-0">
      {children}
    </pre>
  ),
  code: ({ children }) => <code className="rounded bg-sunken px-1 font-mono text-[13px]">{children}</code>,
  table: ({ children }) => (
    <div className="overflow-x-auto">
      <table className="border-collapse text-left">{children}</table>
    </div>
  ),
  th: ({ children }) => <th className="border border-line px-2 py-1 font-semibold">{children}</th>,
  td: ({ children }) => <td className="border border-line px-2 py-1">{children}</td>,
};

/** The headings of text in the item's pane: the item's own are h2 and h3, so the text's go below them, and all read small. */
const paneHeadings: Components = {
  h1: ({ children }) => <h4 className="mt-1 text-[15px] font-semibold first:mt-0">{children}</h4>,
  h2: ({ children }) => <h4 className="mt-1 text-sm font-semibold first:mt-0">{children}</h4>,
  h3: ({ children }) => <h4 className="mt-1 text-sm font-semibold first:mt-0">{children}</h4>,
  h4: ({ children }) => <h5 className="mt-1 text-sm font-semibold first:mt-0">{children}</h5>,
  h5: ({ children }) => <h5 className="mt-1 text-sm font-semibold first:mt-0">{children}</h5>,
  h6: ({ children }) => <h5 className="mt-1 text-sm font-semibold first:mt-0">{children}</h5>,
};

/** The headings of a document's text: the page's own title is the h1, so the text's `#` is an h2, and they read large. */
const documentHeadings: Components = {
  h1: ({ children }) => <h2 className="mt-2 text-2xl font-semibold first:mt-0">{children}</h2>,
  h2: ({ children }) => <h3 className="mt-2 text-xl font-semibold first:mt-0">{children}</h3>,
  h3: ({ children }) => <h4 className="mt-1 text-lg font-semibold first:mt-0">{children}</h4>,
  h4: ({ children }) => <h5 className="mt-1 text-base font-semibold first:mt-0">{children}</h5>,
  h5: ({ children }) => <h5 className="mt-1 text-sm font-semibold first:mt-0">{children}</h5>,
  h6: ({ children }) => <h5 className="mt-1 text-sm font-semibold first:mt-0">{children}</h5>,
};

/** The `a` of the text: a link the URL transform dropped (an unsafe one) reads as the text it was written over. */
function anchor(Link: MarkdownLink): Components["a"] {
  return ({ href, children }) =>
    href === undefined || href === "" ? <span>{children}</span> : <Link href={href}>{children}</Link>;
}

/**
 * The `img` of the text: an address the caller resolves loads, at most the column's width; every other reads as a link
 * to it.
 */
function image(resolveImage: ImageResolver | undefined): Components["img"] {
  return ({ src, alt }) => {
    const url = typeof src === "string" ? resolveImage?.(src) : undefined;
    if (url !== undefined) return <img src={url} alt={alt ?? ""} loading="lazy" className="h-auto max-w-full" />;
    return <LinkedImage src={src} alt={alt} />;
  };
}

/**
 * Keeps on an `img`'s `src` an address the caller resolves (such as Upheap's `image:<sha256>`), which the default
 * transform may drop, and leaves the rest to it.
 */
function urlTransform(resolveImage: ImageResolver | undefined) {
  return (url: string, key: string, node: { tagName?: string }): string =>
    key === "src" && node.tagName === "img" && resolveImage?.(url) !== undefined ? url : defaultUrlTransform(url);
}

const components: Record<"pane" | "document", Components> = {
  pane: { ...baseComponents, ...paneHeadings },
  document: { ...baseComponents, ...documentHeadings },
};

/**
 * Short text in the pane keeps a single newline as a line break, so text written as plain text reads as it was typed.
 * A document is usually written in an editor and hard-wrapped, so its single newlines join, as Markdown has it.
 */
const remarkPlugins = { pane: [remarkGfm, remarkBreaks], document: [remarkGfm] };

/**
 * Markdown text written by people and agents (ux.md, Markdown text), read-only. GitHub-flavoured. `className` sets
 * the text colour. Memoised on the text, so a render that leaves the text alone doesn't parse it again. `variant` sets
 * the headings and line breaks: `"pane"` for text in the item's pane, with small headings, and `"document"` for a
 * document's. `link` renders a link (by default `NewTabLink`), and `resolveImage` gives the URL of an image the caller
 * serves; without it, no image loads. Pass both as stable values (module constants or memoised), or the text's
 * components are made again on each render.
 */
export const Markdown = memo(function Markdown({
  text,
  className = "text-ink",
  variant = "pane",
  link = NewTabLink,
  resolveImage,
}: {
  text: string;
  className?: string;
  variant?: "pane" | "document";
  link?: MarkdownLink;
  resolveImage?: ImageResolver;
}) {
  const used = useMemo(
    () => ({ ...components[variant], a: anchor(link), img: image(resolveImage) }),
    [variant, link, resolveImage],
  );
  const transform = useMemo(() => urlTransform(resolveImage), [resolveImage]);
  return (
    <div className={`flex flex-col gap-2 text-sm leading-normal break-words ${className}`}>
      <ReactMarkdown remarkPlugins={remarkPlugins[variant]} skipHtml urlTransform={transform} components={used}>
        {text}
      </ReactMarkdown>
    </div>
  );
});
