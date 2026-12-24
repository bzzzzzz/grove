// Going over one graph, a record at a time: the list at the side, the record large, and the steps by buttons and keys.
import { ApiError } from "@grove/web-shared/http";
import { Centred, ErrorText } from "@grove/web-shared/states";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, Navigate, useNavigate } from "@tanstack/react-router";
import { useEffect, useEffectEvent, useState } from "react";

import { correct, leaveIfSignedOut, listQuery, readDraft, take, type Choice, type Item, type List } from "../api";
import { Button } from "./Button";
import { Correction } from "./Correction";
import { Details } from "./Details";
import { LastRun, Waiting } from "./Standing";

/** Whether the listed path is the one asked for, which a notice gives without the file's extension. */
function matches(listed: string, asked: string): boolean {
  return listed === asked || (listed.startsWith(`${asked}.`) && !listed.slice(asked.length + 1).includes("/"));
}

/** Whether the person went past it: skipped it, or sent it back. */
const isPassed = (item: Item, passed: ReadonlySet<string>) => [...passed].some((path) => matches(item.path, path));

const STATES = { filed: "Filed", unsure: "Not sure", failed: "Failed" };

/** Why a correction can't be saved any more, whatever its text. */
const OUTDATED =
  "The record has changed since this text was made, so it can't be saved. Copy what you need, cancel, and correct it again.";

/** The steps a record can offer, with their keys, in the order of the buttons. */
const STEPS: { choice: Choice; label: string; key: string }[] = [
  { choice: "accept", label: "Accept", key: "a" },
  { choice: "correct", label: "Correct", key: "c" },
  { choice: "back", label: "Send back", key: "b" },
  { choice: "retry", label: "Try again", key: "r" },
];

function Side({ graph, items, current }: { graph: string; items: Item[]; current?: Item }) {
  return (
    <ul className="flex flex-col gap-0.5">
      {items.map((item) => (
        <li key={item.path}>
          <Link
            to="/g/$graph/$"
            params={{ graph, _splat: item.path }}
            aria-current={item.path === current?.path ? "true" : undefined}
            className="flex min-h-9 flex-col justify-center rounded-lg px-2 py-1 text-sm hover:bg-line/60 aria-[current]:bg-accent/20 pointer-coarse:min-h-11"
          >
            <span className="truncate font-medium">{item.name}</span>
            <span className="truncate text-xs text-muted">
              {item.asking ? "Being asked again…" : STATES[item.state]}
              {item.place ? ` · ${item.place}` : ""}
            </span>
          </Link>
        </li>
      ))}
    </ul>
  );
}

export function Review({ graph, at }: { graph: string; at: string }) {
  const client = useQueryClient();
  const navigate = useNavigate();
  const { data, error } = useQuery(listQuery(graph));
  /** The paths of the records gone past, which stay in the list and don't come up again. */
  const [passed, setPassed] = useState<ReadonlySet<string>>(new Set());
  /** Something was settled here, so an empty list is the end and not how it began. */
  const [settled, setSettled] = useState(false);
  const [busy, setBusy] = useState(false);
  /** Why the last step was refused, and of which record. */
  const [refusal, setRefusal] = useState<{ path: string; why: string } | null>(null);
  /** The record being corrected, as it was listed when its text was read: only that revision is ever written over. */
  const [correction, setCorrection] = useState<{ item: Item; draft: string } | null>(null);

  const items = data?.items ?? [];
  const listed =
    at === "" ? items.find((item) => !isPassed(item, passed)) : items.find((item) => matches(item.path, at));
  const current = correction?.item ?? listed;

  useEffect(() => {
    document.title = `Go over ${graph}`;
  }, [graph]);
  const isCorrecting = correction !== null;
  useEffect(() => {
    // The text would be lost.
    if (!isCorrecting) leaveIfSignedOut(error);
  }, [error, isCorrecting]);

  const go = (path: string, replace = false) => {
    void navigate({ to: "/g/$graph/$", params: { graph, _splat: path }, replace });
  };

  const move = (by: 1 | -1) => {
    const next = items[items.findIndex((item) => item.path === current?.path) + by];
    if (!next || !current) return;
    setRefusal(null);
    go(next.path);
  };

  /** To the next record that isn't passed, from the top again after the last; to the end when there is none. */
  const goOn = (from: Item, leftOut: ReadonlySet<string>) => {
    const index = items.findIndex((item) => item.path === from.path);
    const rest = [...items.slice(index + 1), ...items.slice(0, Math.max(index, 0))];
    go(rest.find((item) => !isPassed(item, leftOut))?.path ?? "");
  };

  const skip = (item: Item) => {
    const all = new Set(passed).add(item.path);
    setPassed(all);
    setRefusal(null);
    goOn(item, all);
  };

  /**
   * Does something about the record, one at a time, and reads the list again if that changed anything or was refused.
   * After a refusal the record stays.
   */
  const run = async (item: Item, changes: boolean, work: () => Promise<void>) => {
    if (busy) return;
    setBusy(true);
    setRefusal(null);
    let isStale = changes;
    try {
      await work();
    } catch (error) {
      isStale = true;
      if (!isCorrecting) leaveIfSignedOut(error);
      setRefusal({ path: item.path, why: error instanceof ApiError ? error.message : "Something went wrong." });
      if (!isCorrecting) go(item.path, true);
    }
    if (isStale) await client.invalidateQueries({ queryKey: listQuery(graph).queryKey });
    setBusy(false);
  };

  /** Takes the settled record out of the list before the server's next answer does, and goes on. */
  const settle = async (item: Item, leftOut = passed) => {
    const { queryKey } = listQuery(graph);
    await client.cancelQueries({ queryKey });
    client.setQueryData<List>(
      queryKey,
      (list) => list && { ...list, items: list.items.filter((one) => one.path !== item.path) },
    );
    setSettled(true);
    goOn(item, leftOut);
  };

  const step = (item: Item, choice: Choice) =>
    run(item, choice !== "correct", async () => {
      if (choice === "correct") {
        setCorrection({ item, draft: await readDraft(graph, item) });
        return;
      }
      const { path } = await take(graph, choice, item);
      if (choice === "retry") {
        // It is asked about for a while, and stays until there is an answer.
        go(item.path, true);
      } else if (choice === "back") {
        const all = new Set(passed).add(path);
        setPassed(all);
        await settle(item, all);
      } else await settle(item);
    });

  const save = async (item: Item, draft: string, text: string) => {
    if (text === draft) {
      setCorrection(null);
      setRefusal({ path: item.path, why: "Nothing was changed." });
      return;
    }
    await run(item, true, async () => {
      await correct(graph, item, text);
      setCorrection(null);
      await settle(item);
    });
  };

  const onKey = useEffectEvent((event: KeyboardEvent) => {
    if (event.metaKey || event.ctrlKey || event.altKey || busy || correction || !current) return;
    if (event.target instanceof HTMLElement && event.target.closest("input, textarea, select")) return;
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
    const wanted = STEPS.find((one) => one.key === key);
    if (key === "j" || key === "ArrowDown") move(1);
    else if (key === "k" || key === "ArrowUp") move(-1);
    // A key held down goes through the list, and settles nothing.
    else if (event.repeat) return;
    else if (key === "s" || key === "ArrowRight") skip(current);
    else if (wanted && !current.asking && current.choices.includes(wanted.choice)) void step(current, wanted.choice);
    else return;
    event.preventDefault();
  });
  useEffect(() => {
    const listen = (event: KeyboardEvent) => onKey(event);
    window.addEventListener("keydown", listen);
    return () => window.removeEventListener("keydown", listen);
  }, []);

  if (!data) return error ? <ErrorText error={error} /> : <Centred>Reading…</Centred>;
  const moved = current ? undefined : data.moved.find((one) => matches(one.from, at))?.to;
  if (at !== "" && moved !== undefined && moved !== at) {
    return <Navigate to="/g/$graph/$" params={{ graph, _splat: moved }} replace />;
  }

  const refused = refusal?.path === (current?.path ?? at) ? refusal.why : null;
  const wasMade = (item: Item) => item.path === correction?.item.path && item.revision === correction.item.revision;
  const outdated = correction && !busy && !items.some(wasMade) ? OUTDATED : null;
  const said = outdated ?? refused ?? current?.refusal ?? (error ? error.message : null);
  const alert = said && (
    <p role="alert" className="rounded-lg bg-overdue-soft px-3 py-2 text-sm whitespace-pre-wrap text-overdue-ink">
      {said}
    </p>
  );
  let shown;
  if (current) {
    shown = (
      <Details graph={graph} item={current} hidesAnswer={isCorrecting}>
        {alert}
        {correction && (
          <Correction
            draft={correction.draft}
            busy={busy}
            onSave={(text) => void save(correction.item, correction.draft, text)}
            onCancel={() => {
              setCorrection(null);
              setRefusal(null);
            }}
          />
        )}
      </Details>
    );
  } else if (busy) {
    // On the way to the next one.
    shown = null;
  } else if (at !== "") {
    shown = (
      <div className="flex flex-col items-center gap-4 py-16 text-center">
        {alert}
        <p className="text-muted">{at} is no longer there to go over.</p>
        {items.length > 0 && (
          <Link to="/g/$graph/$" params={{ graph, _splat: "" }} className="text-accent-ink underline">
            Go over the rest ({items.length})
          </Link>
        )}
      </div>
    );
  } else {
    const more = settled || passed.size > 0 ? "more " : "";
    shown = (
      <Centred>
        Nothing {more}to go over in {graph}.
      </Centred>
    );
  }
  return (
    <div className="flex min-h-dvh flex-col sm:flex-row">
      <aside
        aria-label="To go over"
        inert={isCorrecting}
        className="order-2 flex shrink-0 flex-col gap-4 border-t border-line bg-sunken px-3 py-4 inert:opacity-50 sm:sticky sm:top-0 sm:order-1 sm:h-dvh sm:w-64 sm:overflow-y-auto sm:border-t-0 sm:border-r lg:w-72"
      >
        <div className="flex items-baseline justify-between gap-2 px-2">
          <h1 className="truncate font-semibold">{graph}</h1>
          <Link to="/" className="shrink-0 text-sm text-ink-soft hover:text-ink">
            All graphs
          </Link>
        </div>
        <Side graph={graph} items={items} current={current} />
        <div className="flex flex-col gap-1 px-2">
          <Waiting count={data.waiting} />
          <LastRun why={data.last_run} />
        </div>
      </aside>
      <main className="order-1 flex min-w-0 flex-1 flex-col gap-4 px-4 py-5 sm:order-2 sm:px-6">
        {shown}
        {current && !correction && (
          <div
            role="group"
            aria-label="Steps"
            className="sticky bottom-0 -mx-4 flex flex-wrap items-center gap-2 border-t border-line bg-canvas/95 px-4 py-3 backdrop-blur sm:-mx-6 sm:px-6"
          >
            {STEPS.filter(({ choice }) => current.choices.includes(choice)).map(({ choice, label, key }, index) => (
              <Button
                key={choice}
                keys={key.toUpperCase()}
                main={index === 0}
                disabled={busy || current.asking}
                onClick={() => void step(current, choice)}
              >
                {label}
              </Button>
            ))}
            <Button keys="S" disabled={busy} onClick={() => skip(current)}>
              Skip
            </Button>
            {current.asking && (
              <span role="status" className="text-sm text-muted">
                The agent is being asked again…
              </span>
            )}
          </div>
        )}
      </main>
    </div>
  );
}
