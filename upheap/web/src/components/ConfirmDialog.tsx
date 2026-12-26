import { useId, type ReactNode } from "react";
import { Dialog, Heading, Modal, ModalOverlay } from "react-aria-components";

import { compactButtonClass } from "./buttons";
import { PHONE, useMedia } from "./media";
import { Saving } from "./Saving";
import { Sheet } from "./Sheet";

type Question = {
  title: string;
  /** What is asked. With `bodyId` it is an element of its own with that id, and gets more room. */
  body: ReactNode;
  bodyId?: string;
  confirmLabel: string;
  isOpen?: boolean;
  /** The action is on its way, which can't be cancelled. */
  pending?: boolean;
  onConfirm: () => void;
  onCancel: () => void;
};

/** Asks a question before an action and carries on when confirmed: a centred dialog, on a phone a sheet. */
export function ConfirmDialog(question: Question) {
  return useMedia(PHONE) ? <ConfirmSheet {...question} /> : <ConfirmModal {...question} />;
}

/** The centred dialog. */
export function ConfirmModal({
  title,
  body,
  bodyId,
  confirmLabel,
  isOpen = true,
  pending = false,
  onConfirm,
  onCancel,
}: Question) {
  const ownId = useId();
  return (
    <ModalOverlay
      isOpen={isOpen}
      onOpenChange={(open) => !open && onCancel()}
      className={`fixed inset-0 z-50 flex items-start justify-center bg-black/40 px-4 ${bodyId ? "pt-[14vh]" : "pt-[18vh]"}`}
    >
      <Modal
        className={`w-full rounded-2xl bg-surface p-[22px] text-ink shadow-xl outline-none ${bodyId ? "max-w-[480px]" : "max-w-[440px]"}`}
      >
        <Dialog role="alertdialog" aria-describedby={bodyId ?? ownId} className="flex flex-col gap-3.5 outline-none">
          <Heading slot="title" className="text-base font-semibold break-words">
            {title}
          </Heading>
          {bodyId ? (
            body
          ) : (
            <p id={ownId} className="text-sm break-words text-ink-soft">
              {body}
            </p>
          )}
          <div className="flex flex-wrap items-center justify-end gap-2">
            <button type="button" autoFocus disabled={pending} onClick={onCancel} className={compactButtonClass.quiet}>
              Cancel
            </button>
            <button
              type="button"
              disabled={pending}
              aria-busy={pending || undefined}
              onClick={onConfirm}
              className={compactButtonClass.primary}
            >
              <Saving pending={pending} />
              {confirmLabel}
            </button>
          </div>
        </Dialog>
      </Modal>
    </ModalOverlay>
  );
}

/**
 * The phone's sheet. `aside` says beside its title what it is about, `danger` makes the action's button red, and
 * `problem` is what went wrong, under the buttons. `canCancel` keeps Cancel while something else is pending.
 */
export function ConfirmSheet({
  title,
  body,
  bodyId,
  confirmLabel,
  isOpen = true,
  pending = false,
  aside,
  danger = false,
  problem,
  canCancel = !pending,
  onConfirm,
  onCancel,
}: Question & { aside?: string; danger?: boolean; problem?: ReactNode; canCancel?: boolean }) {
  const ownId = useId();
  return (
    <Sheet
      title={title}
      role="alertdialog"
      describedBy={bodyId ?? ownId}
      isOpen={isOpen}
      onClose={onCancel}
      aside={aside}
    >
      <div className={`flex flex-col pb-1 ${bodyId ? "gap-3" : "gap-2"}`}>
        {bodyId ? (
          body
        ) : (
          <p id={ownId} className="px-1 py-1 text-[15px] break-words text-ink">
            {body}
          </p>
        )}
        <div className="flex flex-col gap-2">
          <button
            type="button"
            autoFocus
            disabled={pending}
            aria-busy={pending || undefined}
            onClick={onConfirm}
            className={`flex min-h-13 items-center justify-center gap-2 rounded-xl text-[15px] font-semibold disabled:not-aria-busy:opacity-40 ${danger ? "bg-overdue-ink text-surface" : "bg-accent text-stone-950"}`}
          >
            <Saving pending={pending} />
            {confirmLabel}
          </button>
          <button
            type="button"
            disabled={!canCancel}
            onClick={onCancel}
            className="min-h-13 rounded-xl border border-line text-[15px] text-ink disabled:opacity-40"
          >
            Cancel
          </button>
          {problem}
        </div>
      </div>
    </Sheet>
  );
}
