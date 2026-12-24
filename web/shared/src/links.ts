// Links and images in a record's text, read as model-spec.md's "Links in text" says.

/** Where a link written in the text goes. */
export type Target =
  | { kind: "record"; path: string; or?: string }
  | { kind: "name"; name: string }
  | { kind: "anchor"; href: string }
  | { kind: "out"; href: string };

/** A wikilink, written into the text as a link to this in-page address so it survives the URL transform. */
const WIKILINK = "#wikilink:";

/** An address with a scheme (`https:`, `mailto:`) or one that starts with `//`: not the graph's. */
const OUTSIDE = /^([a-z][a-z0-9+.-]*:|\/\/)/i;

function decode(segment: string): string {
  try {
    return decodeURIComponent(segment);
  } catch {
    return segment;
  }
}

/** `segments` read from `base`: `.` stays, `..` goes up, and above the root is the root. */
function walk(base: string[], segments: string[]): string {
  const at = [...base];
  for (const segment of segments) {
    if (segment === "" || segment === ".") continue;
    if (segment === "..") at.pop();
    else at.push(segment);
  }
  return at.join("/");
}

/**
 * The record a path written in text names: from the root when it starts with `/`, else from `base`, the record
 * itself when it is a folder and else its home parent. Percent-decoded, with anything after a `#` or a `?` dropped.
 * A blob's extension may stay: `grove` finds `Beta.md` as the record `Beta` (model-spec.md, paths, rule 7).
 */
export function resolvePath(address: string, base: string): string {
  const path = address.replace(/[#?].*$/, "");
  const segments = path.split("/").map(decode);
  return walk(path.startsWith("/") ? [] : base.split("/").filter(Boolean), segments);
}

/** The folder a record's relative links are read from (rule 1). */
export function linkBase(path: string, folder: boolean): string {
  return folder ? path : path.split("/").slice(0, -1).join("/");
}

/**
 * A path written in text, read as core reads it (crates/core/src/links.rs): from `base`, and if nothing is there, from
 * the root, so a link written from the graph's root (as Obsidian's "absolute path in vault" writes them) finds its
 * record too. The server tries `path`, then `or` (such as crates/browse/src/serve.rs, `Or`). A path that starts with `/` is
 * read from the root alone.
 */
function readPath(address: string, base: string): { path: string; or?: string } {
  const path = resolvePath(address, base);
  if (address.startsWith("/")) return { path };
  const fromRoot = resolvePath(address, "");
  return fromRoot === path ? { path } : { path, or: fromRoot };
}

/** The target of a wikilink, written as `#wikilink:<target>`, without its heading. */
function wikilinkTarget(href: string): string {
  return decode(href.slice(WIKILINK.length)).replace(/#.*$/, "");
}

/** Where a link in the text goes, by its address after the URL transform. */
export function readTarget(href: string, base: string): Target {
  if (href.startsWith(WIKILINK)) {
    const target = wikilinkTarget(href);
    // By path when it holds a `/`, from the root, as wikilinks are written; else by name.
    return target.includes("/") ? { kind: "record", path: resolvePath(target, "") } : { kind: "name", name: target };
  }
  if (href.startsWith("#")) return { kind: "anchor", href };
  if (OUTSIDE.test(href)) return { kind: "out", href };
  return { kind: "record", ...readPath(href, base) };
}

/** Where an image in the text loads from: a record by path, or by name for an embed `![[photo.png]]`. */
export type ImageTarget = { path: string; or?: string } | { name: string };

/** The record an image in the text shows, when it is the graph's; `undefined` for a remote one, which never loads. */
export function imageTarget(address: string, base: string): ImageTarget | undefined {
  if (address.startsWith(WIKILINK)) {
    const target = wikilinkTarget(address);
    return target.includes("/") ? { path: resolvePath(target, "") } : { name: target };
  }
  if (address === "" || address.startsWith("#") || OUTSIDE.test(address)) return undefined;
  return readPath(address, base);
}

/** The images a browser shows, which an embed `![[…]]` shows in place; an embed of anything else reads as a link. */
const SHOWN_IMAGE = /\.(png|jpe?g|gif|webp)$/i;

/** `[` and `]` escaped, so the words of a wikilink stay one link's text. */
function escapeWords(words: string): string {
  return words.replace(/[[\]\\]/g, (c) => `\\${c}`);
}

const WIKILINK_PATTERN = /!?\[\[([^[\]|\n]+?)(?:\|([^[\]\n]+?))?\]\]/g;

/** One line's wikilinks as Markdown links, outside its code spans. */
function lineWithLinks(line: string): string {
  // Code spans are left alone: the parts at odd places are between backticks.
  return line
    .split(/(`+[^`]*`+)/)
    .map((part, index) =>
      index % 2 === 1
        ? part
        : part.replace(WIKILINK_PATTERN, (whole: string, target: string, words?: string) => {
            const shown = (words ?? target).trim();
            const address = `${WIKILINK}${encodeURIComponent(target.trim())}`;
            // An embed of an image, `![[photo.png]]`, shows it; any other embed reads as a link to what it embeds.
            const image = whole.startsWith("!") && SHOWN_IMAGE.test(target.trim().replace(/#.*$/, ""));
            return `${image ? "!" : ""}[${escapeWords(shown)}](${address})`;
          }),
    )
    .join("");
}

/**
 * The text with each wikilink, `[[target]]` or `[[target|words]]`, written as a Markdown link to `#wikilink:<target>`,
 * which react-markdown doesn't parse on its own. Fenced code blocks and code spans are left as they are.
 */
export function withWikilinks(text: string): string {
  if (!text.includes("[[")) return text;
  let fence: string | null = null;
  return text
    .split("\n")
    .map((line) => {
      const opening = /^ {0,3}(`{3,}|~{3,})/.exec(line);
      if (fence !== null) {
        if (opening && opening[1]?.[0] === fence[0] && (opening[1]?.length ?? 0) >= fence.length) fence = null;
        return line;
      }
      if (opening?.[1]) {
        fence = opening[1];
        return line;
      }
      return lineWithLinks(line);
    })
    .join("\n");
}
