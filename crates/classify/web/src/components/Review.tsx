// Going over one graph, a suggestion at a time: the list at the side, the suggestion large, and the steps by buttons and
// keys. A form is edited in place, and what the person changed is saved when they accept it.
import { isEmpty } from "@grove/web-shared/FieldInput";
import { fieldClass } from "@grove/web-shared/ui/field";
import { Button } from "@grove/web-shared/ui/Button";
import { leaveIfSignedOut, messageOf } from "@grove/web-shared/http";
import { useWindowKeys } from "@grove/web-shared/keys";
import { Centred, ErrorText } from "@grove/web-shared/ui/states";
import { useQuery, useQueryClient } from "@tanstack/react-query";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useState } from "react";

import {
  change,
  choicesQuery,
  comment,
  correct,
  listQuery,
  settle,
  type Choice,
  type Form,
  type Item,
  type List,
} from "../api";
import { Details } from "./Details";
import { DropBox } from "./DropBox";
import { LastRun, Waiting } from "./Standing";

/** Whether the listed path is the one asked for, which may come without the file's extension. */
function matches(listed: string, asked: string): boolean {
  return listed === asked || (listed.startsWith(`${asked}.`) && !listed.slice(asked.length + 1).includes("/"));
}

/** Where a suggestion is on the page: what it is about, as a notice has it, or itself when two are about one record. */
function addressOf(item: Item, items: Item[]): string {
  const isAlone = items.filter((one) => one.path === item.path).length < 2;
  return isAlone ? item.path : `Inbox/Suggestions/${item.id}`;
}

const isAt = (item: Item, at: string) => matches(item.path, at) || `Inbox/Suggestions/${item.id}` === at;

/** What a suggestion comes to, for the list at the side. */
function summary(item: Item): string {
  if (item.state === "asked") return "Being asked again…";
  if (item.state === "failed") return "No answer";
  if (!item.form) return `${item.changes.length} ${item.changes.length === 1 ? "change" : "changes"}`;
  const { place } = item.form;
  if (place === null) return "No place fits";
  return `${item.sure === false ? "Not sure · " : ""}${place}`;
}

/** The form as it is sent: without what was left empty. */
function tidy(form: Form): Form {
  return {
    ...form,
    fields: Object.fromEntries(Object.entries(form.fields).filter(([, value]) => !isEmpty(value))),
    links: form.links.filter((link) => link.from.trim() !== ""),
  };
}

/** What the person has changed in a form, on the suggestion as it was then: only that one is ever written over. */
interface Draft {
  basis: string;
  form: Form;
}

/** What a step asks for before it is done. */
type Asking = { id: string; what: "comment" | "reject" };

function Side({ graph, items, current }: { graph: string; items: Item[]; current?: Item }) {
  return (
    <ul className="flex flex-col gap-0.5">
      {items.map((item) => (
        <li key={item.id}>
          <Link
            to="/g/$graph/$"
            params={{ graph, _splat: addressOf(item, items) }}
            aria-current={item.id === current?.id ? "true" : undefined}
            className="flex min-h-9 flex-col justify-center rounded-lg px-2 py-1 text-sm hover:bg-line/60 aria-[current]:bg-accent/20 pointer-coarse:min-h-11"
          >
            <span className="truncate font-medium">{item.title}</span>
            <span className="truncate text-xs text-muted">{summary(item)}</span>
          </Link>
        </li>
      ))}
    </ul>
  );
}

/** What the person says to the agent. */
function Comment({ busy, onSend, onCancel }: { busy: boolean; onSend: (text: string) => void; onCancel: () => void }) {
  const [text, setText] = useState("");
  return (
    <form
      className="flex flex-col gap-2"
      onSubmit={(event) => {
        event.preventDefault();
        if (!busy) onSend(text);
      }}
      onKeyDown={(event) => {
        if (event.nativeEvent.isComposing || busy) return;
        if (event.key === "Escape") onCancel();
        if (event.key === "Enter" && (event.metaKey || event.ctrlKey)) {
          event.preventDefault();
          onSend(text);
        }
      }}
    >
      <textarea
        aria-label="Comment for the agent"
        autoFocus
        rows={2}
        value={text}
        disabled={busy}
        placeholder="What it should know. Leave it empty to only try again"
        onChange={(event) => setText(event.target.value)}
        className={`${fieldClass} field-sizing-content resize-none`}
      />
      <div className="flex gap-2">
        <Button type="submit" look="main" keys="⌘↩" disabled={busy}>
          Ask again
        </Button>
        <Button keys="Esc" disabled={busy} onClick={onCancel}>
          Cancel
        </Button>
      </div>
    </form>
  );
}

function Rejection({
  item,
  busy,
  onReject,
  onKeep,
}: {
  item: Item;
  busy: boolean;
  onReject: () => void;
  onKeep: () => void;
}) {
  const capture = item.about?.inInbox && !item.about.gone ? item.about.path : null;
  const question = capture
    ? `Delete ${capture} and its suggestion? This can't be undone.`
    : "Delete this suggestion? What it is about stays as it is.";
  return (
    <div
      role="alertdialog"
      aria-label="Reject"
      aria-describedby="rejection"
      onKeyDown={(event) => {
        if (event.key === "Escape" && !busy) onKeep();
      }}
      className="flex flex-col gap-3 rounded-lg bg-overdue-soft p-3"
    >
      <p id="rejection" className="text-sm break-words text-overdue-ink">
        {question}
      </p>
      <div className="flex gap-2">
        <Button look="danger" disabled={busy} onClick={onReject}>
          Delete
        </Button>
        <Button autoFocus keys="Esc" disabled={busy} onClick={onKeep}>
          Keep
        </Button>
      </div>
    </div>
  );
}

export function Review({ graph, at }: { graph: string; at: string }) {
  const client = useQueryClient();
  const navigate = useNavigate();
  const { data, error } = useQuery(listQuery(graph));
  /** The suggestions gone past, which stay in the list and don't come up again. */
  const [passed, setPassed] = useState<ReadonlySet<string>>(new Set());
  /** Something was settled here, so an empty list is the end and not how it began. */
  const [settled, setSettled] = useState(false);
  const [busy, setBusy] = useState(false);
  /** Why the last step was refused, and of which suggestion. */
  const [refusal, setRefusal] = useState<{ id: string; why: string } | null>(null);
  const [asking, setAsking] = useState<Asking | null>(null);
  /** By suggestion, so that looking at another one loses nothing. */
  const [drafts, setDrafts] = useState<Readonly<Record<string, Draft>>>({});

  const items = data?.items ?? [];
  const isPassed = (item: Item, all = passed) => all.has(item.id) || item.state === "asked";
  // One that is being asked about again, or was skipped, comes up only when it is picked.
  const current = at === "" ? items.find((item) => !isPassed(item)) : items.find((item) => isAt(item, at));
  const draft = current && drafts[current.id];
  const isOutdated = draft !== undefined && draft.basis !== current?.basis;
  const isWriting = Object.keys(drafts).length > 0 || asking !== null;

  useEffect(() => {
    document.title = `Go over ${graph}`;
  }, [graph]);
  useEffect(() => {
    // What was written would be lost.
    if (!isWriting) leaveIfSignedOut(error);
  }, [error, isWriting]);

  const go = (item: Item | undefined) => {
    setRefusal(null);
    setAsking(null);
    const _splat = item ? addressOf(item, items) : "";
    void navigate({ to: "/g/$graph/$", params: { graph, _splat } });
  };

  const move = (by: 1 | -1) => {
    const next = items[items.findIndex((item) => item.id === current?.id) + by];
    if (next && current) go(next);
  };

  /** To the next one that isn't passed, from the top again after the last; to the end when there is none. */
  const goOn = (from: Item, all = passed) => {
    const index = items.findIndex((item) => item.id === from.id);
    const rest = [...items.slice(index + 1), ...items.slice(0, Math.max(index, 0))];
    go(rest.find((item) => !isPassed(item, all)));
  };

  const pass = (item: Item) => {
    const all = new Set(passed).add(item.id);
    setPassed(all);
    goOn(item, all);
  };

  const dropDraft = ({ id }: Item) =>
    setDrafts((held) => Object.fromEntries(Object.entries(held).filter(([one]) => one !== id)));

  /** Changes what is listed before the server's next answer does. */
  const relist = async (changed: (items: Item[]) => Item[]) => {
    const { queryKey } = listQuery(graph);
    await client.cancelQueries({ queryKey });
    client.setQueryData<List>(queryKey, (list) => list && { ...list, items: changed(list.items) });
  };

  /** Does one step at a time and reads the list again; whether it was done. After a refusal the suggestion stays. */
  const run = async (item: Item, work: () => Promise<void>): Promise<boolean> => {
    if (busy) return false;
    setBusy(true);
    setRefusal(null);
    let isDone = true;
    try {
      await work();
    } catch (error) {
      isDone = false;
      if (!isWriting) leaveIfSignedOut(error);
      setRefusal({ id: item.id, why: messageOf(error) });
    }
    await client.invalidateQueries({ queryKey: listQuery(graph).queryKey });
    setBusy(false);
    return isDone;
  };

  /** The suggestion with what the person changed in it. */
  const save = async (item: Item): Promise<Item> => {
    const written = drafts[item.id];
    if (!written) return item;
    const saved = await correct(graph, { id: item.id, basis: written.basis }, tidy(written.form));
    await relist((all) => all.map((one) => (one.id === item.id ? saved : one)));
    dropDraft(item);
    return saved;
  };

  const finish = (item: Item, step: "accept" | "reject") =>
    run(item, async () => {
      await settle(graph, step, step === "accept" ? await save(item) : item);
      dropDraft(item);
      await relist((all) => all.filter((one) => one.id !== item.id));
      // It may have made a folder, and is a record itself to link from.
      if (step === "accept") void client.invalidateQueries({ queryKey: choicesQuery(graph).queryKey });
      setSettled(true);
      goOn(item);
    });

  const askAgain = (item: Item, text: string) =>
    run(item, async () => {
      await comment(graph, item, text);
      // The agent answers anew, so what was changed here is no longer about anything.
      dropDraft(item);
      await relist((all) => all.map((one) => (one.id === item.id ? { ...one, state: "asked" } : one)));
      goOn(item);
    });

  const isAsked = current?.state === "asked";
  // A failed one can be accepted once the person has said where it goes.
  const canAccept =
    current !== undefined && !isOutdated && (draft ? draft.form.place !== null : current.choices.includes("accept"));

  const steps: { key: string; label: string; isOffered: boolean; choice: Choice; take: (item: Item) => void }[] = [
    { key: "a", label: "Accept", choice: "accept", isOffered: canAccept, take: (item) => void finish(item, "accept") },
    {
      key: "t",
      label: "Tell it and ask again",
      choice: "comment",
      isOffered: current?.choices.includes("comment") ?? false,
      take: ({ id }) => setAsking({ id, what: "comment" }),
    },
    {
      key: "r",
      label: "Reject",
      choice: "reject",
      isOffered: current !== undefined,
      take: ({ id }) => setAsking({ id, what: "reject" }),
    },
  ];

  const asked = asking && asking.id === current?.id ? asking.what : null;
  useWindowKeys((event) => {
    if (event.metaKey || event.ctrlKey || event.altKey || busy || asked || !current) return;
    if (event.target instanceof HTMLElement && event.target.closest("input, textarea, select")) return;
    const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
    const wanted = steps.find((step) => step.key === key);
    if (key === "j" || key === "ArrowDown") move(1);
    else if (key === "k" || key === "ArrowUp") move(-1);
    // A key held down goes through the list, and settles nothing.
    else if (event.repeat) return;
    else if (key === "s" || key === "ArrowRight") pass(current);
    else if (wanted?.isOffered) wanted.take(current);
    else return;
    event.preventDefault();
  });

  if (!data) return error ? <ErrorText error={error} /> : <Centred>Reading…</Centred>;

  const refused = current && refusal?.id === current.id ? refusal.why : null;
  const said = refused ?? (error ? messageOf(error) : null);
  const alert = said && (
    <p role="alert" className="rounded-lg bg-overdue-soft px-3 py-2 text-sm whitespace-pre-wrap text-overdue-ink">
      {said}
    </p>
  );
  let shown;
  if (current) {
    shown = (
      <Details
        graph={graph}
        item={current}
        form={draft?.form ?? current.form}
        disabled={busy}
        onForm={(form) =>
          setDrafts((held) => ({
            ...held,
            [current.id]: { basis: held[current.id]?.basis ?? current.basis, form },
          }))
        }
        onChange={(edit, value) =>
          run(current, async () => {
            const changed = await change(graph, current, edit, value);
            await relist((all) => all.map((one) => (one.id === changed.id ? changed : one)));
          })
        }
      >
        {!draft && current.problem && !isAsked && (
          <p className="rounded-lg bg-overdue-soft px-3 py-2 text-sm text-overdue-ink">
            It can't be accepted as it is: {current.problem}
          </p>
        )}
        {isOutdated && (
          <p className="rounded-lg bg-overdue-soft px-3 py-2 text-sm text-overdue-ink">
            The suggestion, or what it is about, has changed since you started to edit it. Copy what you need, and undo
            your changes to see it as it is now.
          </p>
        )}
        {alert}
        {draft && (
          <div className="flex flex-wrap items-center gap-2 text-sm text-muted">
            <Button
              small
              disabled={busy || isOutdated}
              onClick={() => void run(current, async () => void (await save(current)))}
            >
              Save for later
            </Button>
            <Button small disabled={busy} onClick={() => dropDraft(current)}>
              Undo my changes
            </Button>
          </div>
        )}
        {asked === "comment" && (
          <Comment
            busy={busy}
            onSend={(text) => void askAgain(current, text).then((isDone) => isDone && setAsking(null))}
            onCancel={() => setAsking(null)}
          />
        )}
        {asked === "reject" && (
          <Rejection
            item={current}
            busy={busy}
            onReject={() => void finish(current, "reject").then(() => setAsking(null))}
            onKeep={() => setAsking(null)}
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
        <p className="text-muted">There is nothing to go over about {at} any more.</p>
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
  const offered = steps.filter((step) => step.isOffered);
  return (
    <div className="flex min-h-dvh flex-col sm:flex-row">
      <aside
        aria-label="To go over"
        className="order-2 flex shrink-0 flex-col gap-4 border-t border-line bg-sunken px-3 py-4 sm:sticky sm:top-0 sm:order-1 sm:h-dvh sm:w-64 sm:overflow-y-auto sm:border-t-0 sm:border-r lg:w-72"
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
        <DropBox graph={graph} agent={data.agent} destination={data.destination} />
        {shown}
        {current && !asked && (
          <div
            role="group"
            aria-label="Steps"
            className="sticky bottom-0 -mx-4 mt-auto flex flex-wrap items-center gap-2 border-t border-line bg-canvas/95 px-4 py-3 backdrop-blur sm:-mx-6 sm:px-6"
          >
            {offered.map(({ choice, label, key, take }) => (
              <Button
                key={choice}
                keys={key.toUpperCase()}
                look={choice === "accept" ? "main" : choice === "reject" ? "dangerBordered" : "bordered"}
                disabled={busy}
                onClick={() => take(current)}
              >
                {label}
              </Button>
            ))}
            <Button keys="S" disabled={busy} onClick={() => pass(current)}>
              Skip
            </Button>
            {isAsked && (
              <span role="status" className="text-sm text-muted">
                It is being asked again…
              </span>
            )}
          </div>
        )}
      </main>
    </div>
  );
}
