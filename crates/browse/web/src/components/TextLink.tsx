// Links in a record's text and fields: one to a record opens it in place; one out of the graph opens a tab.
import { useQuery } from "@tanstack/react-query";
import { Link } from "@tanstack/react-router";
import type { Plain } from "@grove/web-shared/Fields";
import { readTarget } from "@grove/web-shared/links";
import { NewTabLink } from "@grove/web-shared/Markdown";
import { linkClass } from "@grove/web-shared/ui/text";
import { createContext, useContext, type ReactNode } from "react";

import { resolveQuery } from "../api";

/** What a link in the text is read against: its graph, and the folder its relative links start from. */
export const TextPlace = createContext<{ graph: string; base: string }>({ graph: "", base: "" });

/** A link to the record at `path`, opened in place; with `or`, to the one there when `path` finds none. */
export function RecordLink({
  graph,
  path,
  or,
  children,
}: {
  graph: string;
  path: string;
  or?: string;
  children?: ReactNode;
}) {
  return (
    <Link
      to="/g/$graph/$"
      params={{ graph, _splat: path }}
      search={or === undefined ? {} : { or }}
      className={linkClass}
    >
      {children}
    </Link>
  );
}

/** What a link reads as when it leads nowhere: its words, muted. */
function Unresolved({ children, why }: { children?: ReactNode; why: string }) {
  return (
    <span title={why} className="text-muted underline decoration-dotted">
      {children}
    </span>
  );
}

/** A link by name, to the one record that has it. */
function NameLink({ graph, name, children }: { graph: string; name: string; children?: ReactNode }) {
  const found = useQuery(resolveQuery(graph, name));
  if (found.data) return <RecordLink graph={graph} path={found.data} children={children} />;
  if (found.isPending) return <span>{children}</span>;
  return <Unresolved why={`No one record is named ${name}`}>{children}</Unresolved>;
}

/** A `Ref`: by path, by id, by name, or in another graph, which this reader doesn't open. */
export function RefLink({ graph, to }: { graph: string; to: Plain }) {
  if (typeof to.path === "string") {
    return (
      <RecordLink graph={graph} path={to.path}>
        {to.path || graph}
      </RecordLink>
    );
  }
  if (typeof to.id === "string") {
    return (
      <RecordLink graph={graph} path={`id:${to.id}`}>
        id:{to.id}
      </RecordLink>
    );
  }
  if (typeof to.name === "string") {
    return (
      <NameLink graph={graph} name={to.name}>
        {to.name}
      </NameLink>
    );
  }
  return <span className="text-muted">{JSON.stringify(to)}</span>;
}

/** The text's `link` for `Markdown`: a module constant, which reads its place from `TextPlace`. */
export function TextLink({ href, children }: { href: string; children?: ReactNode }) {
  const { graph, base } = useContext(TextPlace);
  const target = readTarget(href, base);
  switch (target.kind) {
    case "record":
      return <RecordLink graph={graph} path={target.path} or={target.or} children={children} />;
    case "name":
      return <NameLink graph={graph} name={target.name} children={children} />;
    case "anchor":
    case "out":
      return <NewTabLink href={target.href}>{children}</NewTabLink>;
  }
}
