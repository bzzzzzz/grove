// One field of a record on its page: its value, with a pencil when it can be changed there, and then the input in its
// place. It is saved only when asked, by Enter or the button, at the revision the record was read at.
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
  // The revision is the record's when the form opened, so a change made elsewhere since is a conflict; after one, the
  // record's as it is then.
  const [form, setForm] = useState<{ opened: unknown; draft: unknown; revision?: string; isBad?: boolean }>();
  // The pencil takes the focus back from the form.
  const [hasClosed, setHasClosed] = useState(false);
  const client = useQueryClient();
  const record = recordQuery(graph, path).queryKey;

  const save = useMutation({
    mutationFn: async ({ changed, at }: { changed: unknown; at: string }) => {
      await saveField(graph, path, name, changed, at);
      // Waited for, as until then the record on the page still has the old value.
      await client.invalidateQueries({ queryKey: record });
    },
    onSuccess: () => close(),
    onError: (error) => {
      if (!(error instanceof ApiError) || error.code !== "conflict") return;
      void client.invalidateQueries({ queryKey: record });
      setForm((form) => form && { ...form, revision: undefined });
    },
  });

  function close() {
    setForm(undefined);
    setHasClosed(true);
    save.reset();
  }

  const held = plain(value);
  // A field that isn't declared can't be set: `grove apply` refuses it.
  const canChange = decl !== undefined && !decl.many && !Array.isArray(held) && KINDS.includes(decl.kind);
  if (!canChange) return <Value value={value} showRef={showRef} />;

  if (form === undefined) {
    // A link with no path, such as to a record that isn't found, starts empty.
    const opened = decl.kind === "link" && typeof linkedPath(held) !== "string" ? "" : (held ?? "");
    return (
      <div className="flex items-center gap-1">
        <div className="min-w-0 flex-1">
          <Value value={value} showRef={showRef} />
        </div>
        <IconButton
          label={`Change ${name}`}
          autoFocus={hasClosed}
          onClick={() => setForm({ opened, draft: opened, revision })}
        >
          <Pencil aria-hidden="true" className="size-4" />
        </IconButton>
      </div>
    );
  }

  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (save.isPending) return;
    // A link is the same while it leads to the same path.
    const compared = (one: unknown) => (decl.kind === "link" ? (linkedPath(one) ?? one) : one);
    // A number or a date typed in part reads as empty, which would take the field out.
    const isBad = [...event.currentTarget.elements].some(
      (control) => control instanceof HTMLInputElement && control.validity.badInput,
    );
    if (isBad) setForm({ ...form, isBad });
    else if (compared(form.draft) === compared(form.opened)) close();
    else save.mutate({ changed: isEmpty(form.draft) ? null : form.draft, at: form.revision ?? revision });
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
