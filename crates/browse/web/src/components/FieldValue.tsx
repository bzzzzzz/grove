// One field of a record on its page: its value, with a pencil when it can be changed there, and then the input in its
// place. It is saved only when asked, by Enter or the button, at the revision the record was read at. A change of the
// field made elsewhere while the form is open is shown under it, before it is saved over.
import { FieldInput, isEmpty, type FieldDecl } from "@grove/web-shared/FieldInput";
import { Value, type Plain } from "@grove/web-shared/Fields";
import { ApiError, messageOf } from "@grove/web-shared/http";
import { buttonClass, Button, IconButton } from "@grove/web-shared/ui/Button";
import { SavingButton } from "@grove/web-shared/ui/Saving";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Pencil } from "lucide-react";
import { useState, type FormEvent, type KeyboardEvent, type ReactNode } from "react";

import { recordQuery, saveField } from "../api";
import { SignInToSave } from "./TextEditor";

/** The kinds of the one value a field is changed to here. */
const KINDS = ["text", "number", "boolean", "date", "datetime", "choice", "url", "link"];

/** A value as it is, out of the form it is kept in when its declaration doesn't take it. */
const plain = (value: unknown) =>
  typeof value === "object" && value !== null && "kept" in value && "value" in value ? value.value : value;

const linkedPath = (value: unknown) => (value as { to?: { path?: unknown } } | null)?.to?.path;

/** Whether a field so declared is one the page changes. */
export const isChangeable = (decl: FieldDecl | undefined): decl is FieldDecl =>
  decl !== undefined && !decl.many && KINDS.includes(decl.kind);

interface Props {
  graph: string;
  path: string;
  revision: string;
  name: string;
  /** `null` when the record lacks the field. */
  value: unknown;
  decl: FieldDecl | undefined;
  showRef: (to: Plain) => ReactNode;
}

export function FieldValue({ graph, path, revision, name, value, decl, showRef }: Props) {
  // What the form opened with, and what it holds now; none while it is closed.
  const [form, setForm] = useState<{ opened: unknown; draft: unknown; isBad?: boolean }>();
  // The pencil takes the focus back from the form.
  const [hasClosed, setHasClosed] = useState(false);
  const client = useQueryClient();
  const record = recordQuery(graph, path).queryKey;

  const save = useMutation({
    mutationFn: async (changed: unknown) => {
      await saveField(graph, path, name, changed, revision);
      // Waited for, as until then the record on the page still has the old value.
      await client.invalidateQueries({ queryKey: record });
    },
    onSuccess: () => close(),
    onError: (error) => {
      if (error instanceof ApiError && error.code === "conflict") void client.invalidateQueries({ queryKey: record });
    },
  });

  function close() {
    setForm(undefined);
    setHasClosed(true);
    save.reset();
  }

  const held = plain(value);
  // A field that isn't declared can't be set: `grove apply` refuses it.
  const canChange = isChangeable(decl) && !Array.isArray(held);
  if (!canChange) return <Value value={value} showRef={showRef} />;

  // What a form opened now would hold. A link with no path, such as to a record that isn't found, starts empty.
  const current = decl.kind === "link" && typeof linkedPath(held) !== "string" ? "" : (held ?? "");
  // A link is the same while it leads to the same path.
  const compared = (one: unknown) => (decl.kind === "link" ? (linkedPath(one) ?? one) : one);

  if (form === undefined) {
    // A text field may hold a number or a boolean, which is written as text in its input.
    const draft =
      decl.kind === "text" && (typeof current === "number" || typeof current === "boolean") ? String(current) : current;
    return (
      <div className="flex items-center gap-1">
        <div className="min-w-0 flex-1">
          <Value value={value} showRef={showRef} />
        </div>
        <IconButton label={`Change ${name}`} autoFocus={hasClosed} onClick={() => setForm({ opened: current, draft })}>
          <Pencil aria-hidden="true" className="size-4" />
        </IconButton>
      </div>
    );
  }

  // Not while saving, as then it is this form's own value that arrives.
  const hasMoved = !save.isPending && compared(current) !== compared(form.opened);

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (save.isPending) return;
    // A number or a date typed in part reads as empty, which would take the field out.
    const isBad = [...event.currentTarget.elements].some(
      (control) => control instanceof HTMLInputElement && control.validity.badInput,
    );
    if (isBad) setForm({ ...form, isBad });
    else if (!hasMoved && compared(form.draft) === compared(form.opened)) close();
    else save.mutate(isEmpty(form.draft) ? null : form.draft);
  };
  const keys = (event: KeyboardEvent<HTMLFormElement>) => {
    if (event.nativeEvent.isComposing) return;
    if (event.key === "Escape") {
      event.preventDefault();
      // What is on its way can't be taken back.
      if (!save.isPending) close();
    } else if (event.key === "Enter" && !event.shiftKey && !(event.target instanceof HTMLButtonElement)) {
      event.preventDefault();
      event.currentTarget.requestSubmit();
    }
  };
  const code = save.error instanceof ApiError ? save.error.code : undefined;
  return (
    <form noValidate onSubmit={submit} onKeyDown={keys} className="flex flex-col gap-1.5">
      <FieldInput
        label={name}
        decl={decl}
        value={form.draft}
        disabled={false}
        autoFocus
        onChange={(draft) => setForm({ ...form, draft, isBad: false })}
      />
      {hasMoved && (
        <p role="alert" className="rounded-lg bg-accent-soft p-2 text-sm text-accent-ink">
          Changed elsewhere to: {value === null ? "nothing" : <Value value={value} showRef={showRef} />}
        </p>
      )}
      <div className="flex items-center gap-2">
        <SavingButton type="submit" pending={save.isPending} className={buttonClass("main", { small: true })}>
          Save
        </SavingButton>
        <Button look="quiet" small disabled={save.isPending} onClick={close}>
          Cancel
        </Button>
      </div>
      {form.isBad && (
        <p role="alert" className="text-sm text-overdue-ink">
          Not saved. This value isn't complete.
        </p>
      )}
      {save.isError && !form.isBad && (
        <p role="alert" className="text-sm text-overdue-ink">
          {code === "conflict" ? (
            "This record was changed elsewhere. Check the value and save again."
          ) : code === "signed_out" ? (
            <SignInToSave />
          ) : (
            `Not saved. ${messageOf(save.error)}`
          )}
        </p>
      )}
    </form>
  );
}
