import type { FormEvent, ReactNode } from "react";

import { compactButtonClass } from "./buttons";
import { Field } from "./Field";
import { ProblemText } from "./ProblemText";
import { Saving } from "./Saving";
import { useNameAndLinkFields } from "./useNameAndLinkFields";

type NameAndLink = { name: string; slug?: string };

/**
 * Name and Link name for a new team or heap. The server makes the link name from the name when it's left out, so
 * `note` shows the link only once one is typed. `onDone` gets what was made.
 */
export function NameAndLinkForm<T>({
  label,
  nameLabel,
  submitLabel,
  create,
  note,
  onDone,
  onClose,
}: {
  label: string;
  nameLabel: string;
  submitLabel: string;
  create: {
    error: Error | null;
    isPending: boolean;
    reset: () => void;
    mutate: (body: NameAndLink, options: { onSuccess: (made: T) => void }) => void;
  };
  note: (slug: string) => ReactNode;
  onDone: (made: T) => void;
  onClose: () => void;
}) {
  const { formRef, field, name, slug, otherError } = useNameAndLinkFields(create);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    create.mutate({ name, ...(slug !== "" && { slug }) }, { onSuccess: onDone });
  };

  return (
    <form
      ref={formRef}
      aria-label={label}
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          onClose();
        }
      }}
      noValidate
      className="flex flex-col gap-2.5 rounded-xl border border-line bg-surface p-3.5 focus-within:border-accent focus-within:ring-[3px] focus-within:ring-accent-soft"
    >
      <div className="flex flex-wrap gap-2.5">
        <div className="min-w-0 flex-[1_1_200px]">
          <Field label={nameLabel} {...field("name")} autoFocus autoComplete="off" maxLength={100} />
        </div>
        <div className="min-w-0 flex-[1_1_160px]">
          <Field
            label="Link name"
            {...field("slug")}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            maxLength={39}
          />
        </div>
      </div>
      {otherError && <ProblemText error={otherError} className="text-overdue-ink" />}
      <div className="flex flex-wrap items-center gap-2.5">
        <span className="min-w-0 flex-1 text-xs break-words text-muted max-sm:basis-full max-sm:text-[13px]">
          {slug !== "" && note(slug)}
        </span>
        <button
          type="button"
          onClick={onClose}
          className={`${compactButtonClass.quiet} max-sm:ml-auto max-sm:min-h-11`}
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={create.isPending}
          aria-busy={create.isPending || undefined}
          className={`${compactButtonClass.primary} max-sm:min-h-11`}
        >
          <Saving pending={create.isPending} />
          {submitLabel}
        </button>
      </div>
    </form>
  );
}
