// A record, laid out as Upheap lays out a document (DocumentPage.tsx): its title, its text and its children in a column,
// and on a wide screen what describes it in a rail beside them: its type, its fields and the links that point at it. On a
// narrower one, and beside a table or a PDF, which take the whole width, those are above and below the text.
import { Button } from "@grove/web-shared/ui/Button";
import { useMedia } from "@grove/web-shared/media";
import { keepPreviousData, useQuery } from "@tanstack/react-query";
import { Link, Navigate } from "@tanstack/react-router";
import { FieldList } from "@grove/web-shared/Fields";
import { ApiError } from "@grove/web-shared/http";
import { imageTarget, linkBase } from "@grove/web-shared/links";
import { groupLabelClass, linkClass, recordTitleClass } from "@grove/web-shared/ui/text";
import { fileSize, PlainText, RecordText } from "@grove/web-shared/RecordText";
import { Centred, ErrorText } from "@grove/web-shared/ui/states";
import { ChevronRight, Download, ExternalLink, Pencil } from "lucide-react";
import { useMemo, useState, type ReactNode } from "react";

import { blobUrl, frameUrl, namedBlobUrl, pdfUrl, recordQuery, type RecordAnswer } from "../api";
import { Children } from "./Children";
import { FieldValue, isChangeable } from "./FieldValue";
import { isTable, TableText } from "./TableText";
import { TextEditor } from "./TextEditor";
import { Unconfirmed } from "./Unconfirmed";
import { RecordLink, RefLink, TextLink, TextPlace } from "./TextLink";

/** A PDF, which the browser's own viewer shows. */
const isPdf = (mediaType: string | undefined) => mediaType === "application/pdf";

/** A link with an icon before its words. */
const fileLinkClass = `inline-flex items-center gap-1.5 ${linkClass}`;

/** The images a browser shows, which the reader sends to be shown; every other blob is downloaded. */
const SHOWN_IMAGES = ["image/png", "image/jpeg", "image/gif", "image/webp"];

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section aria-label={title} className="flex flex-col gap-2 border-t border-line pt-3 first:border-t-0 first:pt-0">
      <h2 className={groupLabelClass}>{title}</h2>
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
    const mediaType = record.content?.mediaType;
    if (mediaType !== undefined && isTable(mediaType)) return <TableText text={text} mediaType={mediaType} />;
    return <PlainText text={text} />;
  }
  const content = record.content;
  if (!content) return null;
  const url = blobUrl(graph, record.path);
  if (SHOWN_IMAGES.includes(content.mediaType)) {
    // By its hash, as a browser shows the old picture again for an address it has shown.
    const shown = `${url}?v=${encodeURIComponent(content.hash)}`;
    return <img src={shown} alt={record.title} className="h-auto max-w-full rounded-lg border border-line" />;
  }
  const file = (
    <p className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm">
      <a href={url} download className={fileLinkClass}>
        <Download aria-hidden="true" className="size-4" />
        Download {record.name}
        {content.extension ? `.${content.extension}` : ""}
      </a>
      <span className="text-muted">
        {content.mediaType} · {fileSize(content.size)}
      </span>
      {isPdf(content.mediaType) && (
        <a href={pdfUrl(graph, record.path)} target="_blank" rel="noreferrer" className={fileLinkClass}>
          <ExternalLink aria-hidden="true" className="size-4" />
          Open in a new tab
        </a>
      )}
    </p>
  );
  // A browser without a viewer, as on Android, would download the PDF instead of showing it.
  if (!isPdf(content.mediaType) || !navigator.pdfViewerEnabled) return file;
  return (
    <div className="flex flex-col gap-3">
      {file}
      <iframe
        // Another frame for another file, or the old one stays.
        key={content.hash}
        // Chromium opens its viewer with a panel of small pages, which takes a third of the width.
        src={`${pdfUrl(graph, record.path)}#navpanes=0`}
        title={`${record.title}, PDF`}
        className="h-[85dvh] w-full rounded-lg border border-line bg-sunken"
      />
    </div>
  );
}

/** One label and value of the rail, as its fields are. */
function Fact({ label, children }: { label: string; children: ReactNode }) {
  return (
    <div>
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="text-sm break-words text-ink">{children}</dd>
    </div>
  );
}

/** The links that point at the record, and what is wrong with it. */
function Links({ graph, answer }: { graph: string; answer: RecordAnswer }) {
  const { record } = answer;
  const inverses = Object.entries(record.inverses ?? {}).filter(([, from]) => from.length > 0);
  return (
    <>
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
          <ul className="flex flex-col gap-1 text-xs break-words text-muted">
            {record.problems.map((problem, index) => (
              <li key={index}>
                <span className={problem.level === "error" ? "text-overdue-ink" : ""}>{problem.code}</span>:{" "}
                {problem.message}
              </li>
            ))}
          </ul>
        </Section>
      )}
    </>
  );
}

function Record({ graph, answer }: { graph: string; answer: RecordAnswer }) {
  const { record } = answer;
  const [isEditing, setIsEditing] = useState(false);
  const { content, aliases = [] } = record;
  // A table or a page of a PDF takes the width there is; text is read best in a narrower column.
  const takesAll = isTable(content?.mediaType) || isPdf(content?.mediaType);
  // Tailwind's `xl`, from which Upheap's document page has its rail too.
  const isWide = useMedia("(min-width: 80rem)");
  const hasRail = isWide && !takesAll;
  // The fields a program keeps for itself are folded away under the others. Those of the record's type that it lacks and
  // that can be filled here are among the others.
  const declared = answer.declared ?? {};
  const isInternal = (name: string) => declared[name]?.internal === true;
  const entries = Object.entries(record.fields);
  const internal = entries.filter(([name]) => isInternal(name));
  const lacked = (answer.typeFields ?? []).filter(
    (name) => !Object.hasOwn(record.fields, name) && !isInternal(name) && isChangeable(declared[name]),
  );
  const others = [
    ...entries.filter(([name]) => !isInternal(name)),
    ...lacked.map((name): [string, unknown] => [name, null]),
  ];
  const showRef = (to: Record<string, unknown>) => <RefLink graph={graph} to={to} />;
  const fields = (
    <div className="flex flex-col gap-2">
      <FieldList
        fields={Object.fromEntries(others)}
        showRef={showRef}
        renderValue={(name, value) => (
          <FieldValue
            graph={graph}
            path={record.path}
            revision={record.revision}
            name={name}
            value={value}
            decl={declared[name]}
            showRef={showRef}
          />
        )}
      />
      {internal.length > 0 && (
        <details className="group">
          <summary className="flex min-h-8 w-fit cursor-pointer pointer-coarse:min-h-11 list-none items-center gap-1 rounded-md text-xs text-muted [&::-webkit-details-marker]:hidden">
            <ChevronRight aria-hidden="true" className="size-4 group-open:rotate-90" />
            More
          </summary>
          <div className="pt-2">
            <FieldList fields={Object.fromEntries(internal)} showRef={showRef} />
          </div>
        </details>
      )}
    </div>
  );
  const hasFields = others.length > 0 || internal.length > 0;
  // The column is at the same place with a rail and without, so a text being edited outlives a change of the width.
  return (
    <div className="flex items-start gap-8 pt-4">
      <article className={`flex min-w-0 flex-1 flex-col gap-4 ${takesAll ? "" : "max-w-3xl"}`}>
        <header className="flex flex-col gap-2">
          {record.path !== "" && <Crumbs graph={graph} path={record.path} />}
          <div className="flex items-start justify-between gap-3">
            <h1 className={`min-w-0 break-words ${recordTitleClass}`}>{record.title}</h1>
            {answer.editable && !isEditing && (
              <Button small onClick={() => setIsEditing(true)}>
                <Pencil aria-hidden="true" className="size-3.5" />
                Edit
              </Button>
            )}
          </div>
          {!hasRail && (
            <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm text-muted">
              <span className="font-mono" title="Type">
                {record.resolved.name}
              </span>
              {aliases.length > 0 && <span>also {aliases.join(", ")}</span>}
            </div>
          )}
        </header>
        {/* An editor holds the person's draft, and not the text they would confirm. */}
        {!isEditing && <Unconfirmed graph={graph} answer={answer} showRef={showRef} />}
        {!hasRail && hasFields && <div className="border-t border-line pt-3">{fields}</div>}
        {isEditing ? (
          <TextEditor graph={graph} answer={answer} onClose={() => setIsEditing(false)} />
        ) : (
          <Content graph={graph} answer={answer} />
        )}
        {record.children.length > 0 && (
          <Section title="Children">
            <Children graph={graph} path={record.path} />
          </Section>
        )}
        {!hasRail && <Links graph={graph} answer={answer} />}
      </article>
      {hasRail && (
        <aside
          aria-label="About this record"
          className="sticky top-4 flex max-h-[calc(100dvh-2rem)] w-72 shrink-0 flex-col gap-4 overflow-y-auto rounded-xl border border-line bg-surface p-4"
        >
          <Section title="About">
            <dl className="flex flex-col gap-2">
              <Fact label="Type">
                <span className="font-mono text-[13px]">{record.resolved.name}</span>
              </Fact>
              {aliases.length > 0 && <Fact label="Also">{aliases.join(", ")}</Fact>}
              {content && (
                <Fact label="File">
                  {content.mediaType} · {fileSize(content.size)}
                </Fact>
              )}
            </dl>
            {/* The rail is narrow, so a field's label is over its value. */}
            <div className="[&_dl]:gap-2 [&_dl>div]:flex-col [&_dl>div]:items-stretch [&_dl>div]:gap-0">{fields}</div>
          </Section>
          <Links graph={graph} answer={answer} />
        </aside>
      )}
    </div>
  );
}

const onwardClass = `mt-3 inline-block text-sm ${linkClass}`;

/** What shows in place of a record that isn't there, with the link that leads on. */
function Nothing({ title, why, children }: { title: string; why?: string; children: ReactNode }) {
  return (
    <div className="py-16 text-center">
      <p className="text-lg font-semibold">{title}</p>
      {why !== undefined && <p className="mt-1 text-sm text-muted">{why}</p>}
      {children}
    </div>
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
  // With a record on screen, a failure to read it again keeps it there, and with it a text that is being edited.
  if (read.data === undefined) {
    const error = read.error;
    if (error instanceof ApiError && error.code === "not_found") {
      return (
        <Nothing title="No such record" why={error.message}>
          <Link to="/g/$graph/$" params={{ graph, _splat: "" }} className={onwardClass}>
            Go to {graph}
          </Link>
        </Nothing>
      );
    }
    if (error instanceof ApiError && error.code === "unknown_graph") {
      return (
        <Nothing title={error.message}>
          <Link to="/" className={onwardClass}>
            Go to the first graph
          </Link>
        </Nothing>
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
      {read.isError && (
        <p role="alert" className="mt-4 rounded-lg bg-overdue-soft p-3 text-sm text-overdue-ink">
          {read.error instanceof ApiError && read.error.code === "not_found"
            ? "This record isn't there any more. This is how it was."
            : `This may be out of date. ${read.error.message}`}
        </p>
      )}
      <Record key={`${shownGraph}/${record.path}`} graph={shownGraph} answer={read.data} />
    </div>
  );
}
