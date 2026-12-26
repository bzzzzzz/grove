import { useState, type ReactNode } from "react";

import type { Item, ItemState } from "../api/schema";
import { ConfirmDialog } from "@grove/web-shared/ui/ConfirmDialog";
import { InlineConfirm } from "./InlineConfirm";
import { isClosed } from "./labels";
import { rowOf, type ChangeState } from "./ItemRow";
import { useFocusAfterRender } from "./useFocusAfterRender";

/** What Take back asks before it takes an item back from an agent, on the item and on a stuck row. */
export const TAKE_BACK_QUESTION = "Take this back from the agent? It stops, and what it changed stays.";

/** The question in place of the button that asked it. */
export function TakeBackConfirm({
  takeBack,
  onConfirm,
  onCancel,
}: {
  takeBack: { isPending: boolean; error: Error | null };
  onConfirm: () => void;
  onCancel: () => void;
}) {
  return (
    <InlineConfirm
      question={TAKE_BACK_QUESTION}
      confirmLabel="Take back"
      pending={takeBack.isPending}
      error={takeBack.error}
      onConfirm={onConfirm}
      onCancel={onCancel}
    />
  );
}

/**
 * Whether moving `item` to `state` takes it back from the agent that has it: starting it, or closing it. The server does the take back with the change; this tells the client to ask
 * first. Blocking and reopening leave the turn alone.
 */
export const takesBack = (item: Pick<Item, "turn" | "state">, state: ItemState) =>
  item.turn != null && (isClosed(state) || (state === "in_progress" && item.state !== "in_progress"));

/** The verb a change to `state` is named by in the questions: "Starting it" and "Closing it". */
export const gerund = (state: ItemState) => (state === "in_progress" ? "Starting" : "Closing");

/** The word the confirm button ends with, after "Take back and": start, close, or for Done, mark done. */
const doing = (state: ItemState) => (state === "in_progress" ? "start" : state === "done" ? "mark done" : "close");

/** The question the list asks before it moves an item an agent has, naming the item. */
const rowQuestion = (item: Item, state: ItemState) =>
  state === "done"
    ? `An agent has “${item.title}”. Marking it done takes it back from the agent.`
    : `An agent has “${item.title}”. ${gerund(state)} it takes it back from the agent.`;

/**
 * Wraps the list's `ChangeState` so a state change of an item an agent has asks first (ux.md, The list): a dialog on a
 * wide screen and a sheet on a phone, naming the item. Everything that changes a state from the list goes through it,
 * play, the done buttons, the swipes, `x` and `s`. Cancel puts a swiped row back, through the change's `onError`,
 * and gives the focus to the row's link. Render `confirm` once, anywhere.
 */
export function useConfirmAgentStateChange(change: ChangeState): { onChangeState: ChangeState; confirm: ReactNode } {
  const [asking, setAsking] = useState<{ item: Item; state: ItemState; onError: (() => void) | undefined } | null>(
    null,
  );
  const onChangeState: ChangeState = (item, state, onError) => {
    if (takesBack(item, state)) setAsking({ item, state, onError });
    else change(item, state, onError);
  };
  const focusAfterRender = useFocusAfterRender();
  const stop = () => setAsking(null);
  const confirm = asking && (
    <ConfirmDialog
      title="Take back from the agent?"
      body={rowQuestion(asking.item, asking.state)}
      confirmLabel={`Take back and ${doing(asking.state)}`}
      onConfirm={() => {
        stop();
        change(asking.item, asking.state, asking.onError);
      }}
      onCancel={() => {
        stop();
        asking.onError?.();
        focusAfterRender(() => rowOf(asking.item.key));
      }}
    />
  );
  return { onChangeState, confirm };
}
