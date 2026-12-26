import { Centred } from "@grove/web-shared/states";
import { Markdown } from "@grove/web-shared/Markdown";
import { Link, useNavigate } from "@tanstack/react-router";
import { useEffect, useRef, type ComponentProps } from "react";

import type { HeapRef } from "../api/client";
import type { WaitingRow } from "../api/schema";
import { useHeap } from "../api/queries/heaps";
import { useItem } from "../api/queries/items";
import { useMe, useWaiting } from "../api/queries/me";
import { BlockerGoneRow, blockerGoneWord, type GoneBlocker } from "../components/BlockerGoneRow";
import { textLinkClass, fieldLabelClass } from "../components/buttons";
import { InlineError, PageError } from "../components/ErrorText";
import { kindWord, QuestionRow } from "../components/ItemQuestions";
import { proposalSummary } from "../components/proposalSummary";
import { useOpensFullScreen } from "../components/ItemPane";
import { StuckRow } from "../components/StuckRow";
import { titleTeam } from "../components/teamName";
import { isFocusLost, useWaitNotes, WaitNotes } from "../components/waitNotes";
import { pageTitleClass, pageSubtitleClass } from "../components/sectionHeading";

/** A stuck turn's or a gone blocker's row has its item's ID and its kind for a key; a question's row has the question's number. */
const rowKey = (row: WaitingRow) =>
  row.kind === "question" ? `${row.item.id}:${row.question?.number}` : `${row.item.id}:${row.kind}`;

/** The attribute that marks a row's element, under its `data-item`. */
const rowMark = (row: WaitingRow) =>
  row.kind === "stuck"
    ? "[data-stuck]"
    : row.kind === "blocker_gone" || row.kind === "blocker_left_team"
      ? "[data-blocker-gone]"
      : `[data-question="${row.question?.number}"]`;
/** The gone blocker a row shows: one that moved to another team has no blocker, only what may be done about it. */
const goneBlockerOf = (row: WaitingRow): GoneBlocker | null =>
  row.kind === "blocker_gone" && row.blocker
    ? row.blocker
    : row.kind === "blocker_left_team" && row.left_team
      ? { item: null, gone: { how: "moved", moved_to: null }, allowed_actions: row.left_team.allowed_actions }
      : null;
const heapOf = (row: WaitingRow): HeapRef => ({ team: row.heap.team_slug, heap: row.heap.slug });

/**
 * Every open question across the person's heaps, every item whose agent turn is stuck, and every blocked item whose
 * blocker is gone, most important first, each answered or let go in its row (ux.md, Waiting for me). The rows are the item's open-question rows in Waits for you, with a head line
 * that says which item and heap they are on.
 */
export function WaitingPage() {
  const { data: me } = useMe();
  const waiting = useWaiting();
  const navigate = useNavigate();
  const opensFull = useOpensFullScreen();
  const heading = useRef<HTMLHeadingElement>(null);
  const list = useRef<HTMLUListElement>(null);
  const notes = useWaitNotes();
  // The row just replied to and where it was: once it has left, the focus goes on to the row that took its place.
  const repliedTo = useRef<{ key: string; index: number } | null>(null);
  // Questions, stuck turns and gone blockers; a kind this client doesn't know is left out. The heading keeps the
  // server's count.
  const rows = (waiting.data?.rows ?? []).filter(
    (row) => (row.kind === "question" && row.question) || (row.kind === "stuck" && row.stuck) || goneBlockerOf(row),
  );

  useEffect(() => {
    const replied = repliedTo.current;
    if (replied === null || rows.some((row) => rowKey(row) === replied.key)) return;
    repliedTo.current = null;
    if (!isFocusLost()) return;
    const next = rows[replied.index];
    const first = next
      ? list.current?.querySelector<HTMLElement>(
          `[data-item="${next.item.id}"]${rowMark(next)} :is(input, textarea, button, a[aria-label]):not([data-details]):not(:disabled)`,
        )
      : undefined;
    (first ?? heading.current)?.focus();
  });

  if (!me) return null;
  const count = waiting.data?.count ?? 0;
  // A person belongs to one team or several; the team's name helps only when there are several.
  const manyTeams = me.teams.length > 1;

  return (
    <main className="flex flex-col gap-3.5 text-sm max-sm:text-[15px]">
      <span role="status" className="sr-only">
        {notes.message}
      </span>
      <div className="mt-6 flex flex-col gap-1">
        <h1 ref={heading} tabIndex={-1} className={`${pageTitleClass} outline-none`}>
          Waiting for me{count > 0 && ` · ${count}`}
        </h1>
        <p className={pageSubtitleClass}>All heaps, most important first</p>
      </div>
      <WaitNotes notes={notes} />
      {waiting.isPending ? (
        <Centred>Loading…</Centred>
      ) : waiting.data === undefined ? (
        <PageError error={waiting.error} />
      ) : rows.length === 0 ? (
        <div className="py-16 text-center">
          <p>Nothing waits for you.</p>
          <p className="mt-1 text-[13px] text-muted">
            Questions from agents, and work whose blocker was closed, show up here.
          </p>
        </div>
      ) : (
        <>
          <ul ref={list} className="flex flex-col divide-y divide-line">
            {rows.map((row) => {
              const gone = goneBlockerOf(row);
              const { title } = row.item;
              const shared = {
                heapRef: heapOf(row),
                item: row.item,
                line: <RowLine row={row} team={manyTeams ? titleTeam(me, heapOf(row)) : undefined} />,
              };
              // Focus goes on from the row once it has left.
              const leaves = () => {
                repliedTo.current = { key: rowKey(row), index: rows.indexOf(row) };
              };
              if (gone) {
                return (
                  <BlockerGoneRow
                    key={rowKey(row)}
                    {...shared}
                    blocker={gone}
                    open
                    onUnblocked={() => {
                      leaves();
                      notes.unblocked(title);
                    }}
                    onElsewhere={() => {
                      leaves();
                      notes.changedElsewhere();
                    }}
                  />
                );
              }
              if (row.kind === "stuck" && row.stuck) {
                return (
                  <StuckRow
                    key={rowKey(row)}
                    {...shared}
                    stuck={row.stuck}
                    onRetried={() => {
                      leaves();
                      notes.retried(title);
                    }}
                    onTakenBack={() => {
                      leaves();
                      notes.tookBack(title);
                    }}
                    onElsewhere={() => {
                      leaves();
                      notes.changedElsewhere();
                    }}
                  />
                );
              }
              return (
                row.question && (
                  <QuestionOrProposal
                    key={rowKey(row)}
                    {...shared}
                    question={row.question}
                    context={<RowContext heapRef={heapOf(row)} itemKey={row.item.key} heapName={row.heap.name} />}
                    title={title}
                    openTo={() =>
                      void navigate({
                        to: "/teams/$team/heaps/$heap/items/$item",
                        params: { ...heapOf(row), item: row.item.key },
                        search: opensFull ? { full: 1 } : undefined,
                        state: (prev) => ({ ...prev, closesBack: true }),
                      })
                    }
                    onReplied={(question) => {
                      leaves();
                      notes.replied(question);
                    }}
                    onElsewhere={(question) => {
                      leaves();
                      notes.repliedElsewhere(question);
                    }}
                    onRefused={(question, comment) => {
                      leaves();
                      notes.refusedReply(question, comment);
                    }}
                  />
                )
              );
            })}
          </ul>
          {count > rows.length && (
            <p className="text-[13px] text-muted">
              Showing the {rows.length} most important of {count}.
            </p>
          )}
        </>
      )}
    </main>
  );
}

/** A question's row; a done proposal's has its summary too. */
function QuestionOrProposal(props: ComponentProps<typeof QuestionRow>) {
  return props.question.kind === "done_proposal" ? <ProposalRow {...props} /> : <QuestionRow {...props} />;
}

/** A done proposal's row, with its summary from the item, which is fetched for it alone (and shared with Context). */
function ProposalRow(props: ComponentProps<typeof QuestionRow>) {
  const item = useItem(props.heapRef, props.item.key);
  return <QuestionRow {...props} summary={item.data ? proposalSummary(item.data) : undefined} />;
}

/**
 * "Question · <item> · <heap> · <team> · step “…”", "Stuck · <item> · <heap> · <team>" or "Blocker closed · <item> ·
 * <heap> · <team>": which item the row is on, and where.
 */
function RowLine({ row, team }: { row: WaitingRow; team: string | undefined }) {
  const gone = goneBlockerOf(row);
  const opensFull = useOpensFullScreen();
  return (
    <p className="text-xs break-words text-muted">
      {gone ? blockerGoneWord(gone.gone) : row.kind === "stuck" || !row.question ? "Stuck" : kindWord(row.question)}
      {" · "}
      <Link
        to="/teams/$team/heaps/$heap/items/$item"
        params={{ ...heapOf(row), item: row.item.key }}
        search={opensFull ? { full: 1 } : undefined}
        // Closing the item goes back here, not to the heap's list.
        state={(prev) => ({ ...prev, closesBack: true })}
        // What closing the item focuses on the way back (`focusRowOf`), as a list row's link is.
        data-row-link={row.item.key}
        // A finger gets a 44 px target: padding on an inline link grows what it catches without changing the line, so a
        // long title still wraps in place.
        className={`font-medium ${textLinkClass} pointer-coarse:py-4`}
      >
        {row.item.title}
      </Link>
      {` · ${row.heap.name}`}
      {team && ` · ${team}`}
      {row.step_title && ` · step “${row.step_title}”`}
    </p>
  );
}

/** The item's context and its heap's, as Markdown text. Fetched when this is shown, not with the page. */
function RowContext({ heapRef, itemKey, heapName }: { heapRef: HeapRef; itemKey: string; heapName: string }) {
  const item = useItem(heapRef, itemKey);
  const heap = useHeap(heapRef);
  const part = (title: string, query: { isPending: boolean; error: Error | null }, text: string | null | undefined) => (
    <div className="flex flex-col gap-0.5">
      <h2 className={fieldLabelClass}>{title}</h2>
      {query.isPending ? (
        <p className="text-sm text-muted">Loading…</p>
      ) : query.error ? (
        <InlineError error={query.error} message={query.error.message} />
      ) : text ? (
        <Markdown text={text} className="text-ink-soft" />
      ) : (
        <p className="text-sm text-muted">No context</p>
      )}
    </div>
  );
  return (
    <div className="flex flex-col gap-2 pl-1">
      {part("This item", item, item.data?.description)}
      {part(heapName, heap, heap.data?.context)}
    </div>
  );
}
