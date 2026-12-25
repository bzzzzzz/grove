// A record, laid out as Upheap lays out a document (DocumentPage.tsx): its title and type, its fields, its text, then
// its children and the links that point at it.
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link, Navigate } from "@tanstack/react-router";
import { FieldList } from "@grove/web-shared/Fields";
import { ApiError } from "@grove/web-shared/http";
import { imageTarget, linkBase } from "@grove/web-shared/links";
import { linkClass } from "@grove/web-shared/Markdown";
import { fileSize, PlainText, RecordText } from "@grove/web-shared/RecordText";
import { Centred, ErrorText } from "@grove/web-shared/states";
import { Download } from "lucide-react";
import { useMemo, type ReactNode } from "react";

import { blobUrl, frameUrl, namedBlobUrl, recordQuery, type RecordAnswer } from "../api";
import { RecordLink, RefLink, TextLink, TextPlace } from "./TextLink";

/** The images a browser shows, which the reader sends to be shown; every other blob is downloaded. */
const SHOWN_IMAGES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2 border-t border-line pt-3">
      <h2 className="text-xs font-semibold tracking-wide text-ink-soft uppercase">{title}</h2>
      {children}
    </section>
  );
}

/** The records above this one, each a link. */
function Crumbs({ graph, path }: { graph: string; path: string }) {
  const segments = path.split("/").filter(Boolean);
  return (
    <nav aria-label="Path" className="flex flex-wrap items-center gap-x-1 text-sm text-muted">
      <Link to="/g/$graph/$" params={{ graph, _splat: "" }} className="hover:text-ink hover:underline">
        {graph}
      </Link>
      {segments.slice(0, -1).map((segment, index) => (
        <span key={index} className="flex items-center gap-x-1">
          <span aria-hidden="true">/</span>
          <Link
            to="/g/$graph/$"
            params={{ graph, _splat: segments.slice(0, index + 1).join("/") }}
            className="hover:text-ink hover:underline"
          >
            {segment}
          </Link>
        </span>
      ))}
    </nav>
  );
}

function Content({ graph, answer }: { graph: string; answer: RecordAnswer }) {
  const { record, text, textKind } = answer;
  const base = linkBase(record.path, answer.folder ?? false);
  const place = useMemo(() => ({ graph, base }), [graph, base]);
  const resolveImage = useMemo(
    () => (address: string) => {
      const target = imageTarget(address, base);
      if (target === undefined) return undefined;
      return "name" in target ? namedBlobUrl(graph, target.name) : blobUrl(graph, target.path, target.or);
    },
    [graph, base],
  );
  if (textKind === "markdown") {
    return (
      <TextPlace.Provider value={place}>
        <RecordText
          parts={answer.blocks ?? []}
          link={TextLink}
          resolveImage={resolveImage}
          frameUrl={(block) => frameUrl(graph, record.path, block)}
        />
      </TextPlace.Provider>
    );
  }
  if (textKind === "plain" && text !== undefined) {
    return <PlainText text={text} />;
  }
  const content = record.content;
  if (!content) return null;
  const url = blobUrl(graph, record.path);
  if (SHOWN_IMAGES.includes(content.mediaType)) {
    return <img src={url} alt={record.title} className="h-auto max-w-full rounded-lg border border-line" />;
  }
  return (
    <p className="flex flex-wrap items-center gap-2 text-sm">
      <a href={url} download className={`inline-flex items-center gap-1.5 ${linkClass}`}>
        <Download aria-hidden="true" className="size-4" />
        Download {record.name}
        {content.extension ? `.${content.extension}` : ""}
      </a>
      <span className="text-muted">
        {content.mediaType} · {fileSize(content.size)}
      </span>
    </p>
  );
}

function Record({ graph, answer }: { graph: string; answer: RecordAnswer }) {
  const { record } = answer;
  const inverses = Object.entries(record.inverses ?? {}).filter(([, from]) => from.length > 0);
  return (
    <article className="flex max-w-3xl flex-col gap-4 pt-4">
      <header className="flex flex-col gap-2">
        {record.path !== "" && <Crumbs graph={graph} path={record.path} />}
        <h1 className="text-2xl font-semibold break-words">{record.title}</h1>
        <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted">
          <span className="font-mono" title="Type">
            {record.resolved.name}
          </span>
          {record.aliases && record.aliases.length > 0 && <span>also {record.aliases.join(", ")}</span>}
        </div>
      </header>
      {Object.keys(record.fields ?? {}).length > 0 && (
        <div className="border-t border-line pt-3">
          <FieldList fields={record.fields} showRef={(to) => <RefLink graph={graph} to={to} />} />
        </div>
      )}
      <Content graph={graph} answer={answer} />
      {record.children.length > 0 && (
        <Section title="Children">
          <ul className="flex flex-col gap-1 text-sm">
            {record.children.map((child) => (
              <li key={child.path}>
                <RecordLink graph={graph} path={child.path}>
                  {child.title}
                </RecordLink>
              </li>
            ))}
          </ul>
        </Section>
      )}
      {inverses.length > 0 && (
        <Section title="Linked from">
          <div className="flex flex-col gap-3">
            {inverses.map(([name, from]) => (
              <div key={name} className="flex flex-col gap-1">
                <h3 className="text-sm font-medium text-ink-soft">{name}</h3>
                <ul className="flex flex-col gap-1 text-sm">
                  {from.map((link, index) => (
                    <li key={`${link.from.path}-${index}`}>
                      <RecordLink graph={graph} path={link.from.path}>
                        {link.from.title}
                      </RecordLink>
                      {link.note && <span className="text-muted"> ({link.note})</span>}
                    </li>
                  ))}
                </ul>
              </div>
            ))}
          </div>
        </Section>
      )}
      {record.problems.length > 0 && (
        <Section title="Problems">
          <ul className="flex flex-col gap-1 text-xs text-muted">
            {record.problems.map((problem, index) => (
              <li key={index}>
                <span className={problem.level === "error" ? "text-overdue-ink" : ""}>{problem.code}</span>:{" "}
                {problem.message}
              </li>
            ))}
          </ul>
        </Section>
      )}
    </article>
  );
}

/** The record at `path`, or with `or`, the one there when `path` finds none, as a link in text names it. The record that
 * was on screen stays until this one is there. */
export function RecordPage({ graph, path, or }: { graph: string; path: string; or?: string }) {
  const read = useQuery({ ...recordQuery(graph, path, or), placeholderData: keepPreviousData });
  if (read.isPending) {
    return (
      <Centred>
        <span className="late">Loading…</span>
      </Centred>
    );
  }
  if (read.isError) {
    const error = read.error;
    if (error instanceof ApiError && error.code === "not_found") {
      return (
        <div className="py-16 text-center">
          <p className="text-lg font-semibold">No such record</p>
          <p className="mt-1 text-sm text-muted">{error.message}</p>
          <Link to="/g/$graph/$" params={{ graph, _splat: "" }} className={`mt-3 inline-block text-sm ${linkClass}`}>
            Go to {graph}
          </Link>
        </div>
      );
    }
    if (error instanceof ApiError && error.code === "unknown_graph") {
      return (
        <div className="py-16 text-center">
          <p className="text-lg font-semibold">{error.message}</p>
          <Link to="/" className={`mt-3 inline-block text-sm ${linkClass}`}>
            Go to the first graph
          </Link>
        </div>
      );
    }
    return <ErrorText error={error} />;
  }
  // A path written another way, such as with its extension or in other case, shows at the record's own address.
  if (!read.isPlaceholderData && read.data.record.path !== path) {
    return <Navigate to="/g/$graph/$" params={{ graph, _splat: read.data.record.path }} replace />;
  }
  const { graph: shownGraph, record } = read.data;
  return (
    <div aria-busy={read.isPlaceholderData} className="late-dim">
      <Record key={`${shownGraph}/${record.path}`} graph={shownGraph} answer={read.data} />
    </div>
  );
}
