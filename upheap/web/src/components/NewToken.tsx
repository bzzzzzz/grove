// Making a token whose secret is shown once: the form, and what shows it. For the Tokens card on Account and for a
// worker's token on Agents.
import { fieldBoxClass } from "@grove/web-shared/ui/field";
import { useEffect, useRef, useState, type FormEvent, type ReactNode } from "react";

import type { PersonalTokenExpiry } from "../api/schema";
import { compactButtonClass, fieldLabelClass } from "./buttons";
import { useCopyText } from "./copyLink";
import { ProblemText } from "./ProblemText";
import { SavingButton } from "@grove/web-shared/ui/Saving";

const fieldClass = `text-sm max-sm:text-base ${fieldBoxClass}`;

const expiries: readonly { value: PersonalTokenExpiry; label: string }[] = [
  { value: "30_days", label: "30 days" },
  { value: "90_days", label: "90 days" },
  { value: "1_year", label: "1 year" },
  { value: "never", label: "Never" },
];

/** The token just made. Its secret lives only here, in state: leaving the page drops it. */
export type Made = { name: string; secret: string };

/** The form that makes a token: its name and how long it lasts, out of what is `offered`. */
export function MakeTokenForm({
  offered,
  placeholder,
  pending,
  error,
  onCancel,
  onMake,
}: {
  offered: readonly PersonalTokenExpiry[] | undefined;
  placeholder: string;
  pending: boolean;
  error: Error | null;
  onCancel: () => void;
  onMake: (name: string, expires: PersonalTokenExpiry) => void;
}) {
  const choices = expiries.filter((expiry) => offered?.includes(expiry.value));
  const [name, setName] = useState("");
  const [expires, setExpires] = useState<PersonalTokenExpiry>("90_days");
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    if (name.trim() === "") return;
    onMake(name, expires);
  };
  return (
    <form
      aria-label="Make a token"
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          event.stopPropagation();
          onCancel();
        }
      }}
      className="mt-3 flex flex-wrap items-end gap-x-3 gap-y-3"
    >
      <label className="flex min-w-0 flex-1 basis-48 flex-col gap-1.5">
        <span className={fieldLabelClass}>Name</span>
        <input
          autoFocus
          required
          maxLength={64}
          value={name}
          onChange={(event) => setName(event.target.value)}
          placeholder={placeholder}
          className={fieldClass}
        />
      </label>
      <label className="flex min-w-0 basis-36 flex-col gap-1.5">
        <span className={fieldLabelClass}>Expires</span>
        <select
          value={expires}
          onChange={(event) => setExpires(event.target.value as PersonalTokenExpiry)}
          className={fieldClass}
        >
          {choices.map((expiry) => (
            <option key={expiry.value} value={expiry.value}>
              {expiry.label}
            </option>
          ))}
        </select>
      </label>
      <div className="flex items-center gap-2">
        <SavingButton
          pending={pending}
          type="submit"
          disabled={name.trim() === ""}
          className={compactButtonClass.primary}
        >
          Make token
        </SavingButton>
        <button type="button" onClick={onCancel} className={compactButtonClass.quiet}>
          Cancel
        </button>
      </div>
      <ProblemText error={error} className="text-overdue-ink" />
    </form>
  );
}

/** The secret, shown once, with how to use it as `children`. */
export function MadeToken({ made, onDone, children }: { made: Made; onDone: () => void; children: ReactNode }) {
  const { copied, copy } = useCopyText();
  const field = useRef<HTMLInputElement>(null);
  // The clipboard wasn't there: the secret is selected to copy by hand.
  const [manual, setManual] = useState(false);
  const copyButton = useRef<HTMLButtonElement>(null);
  useEffect(() => copyButton.current?.focus(), []);

  const copySecret = async () => {
    const ok = await copy(made.secret);
    setManual(!ok);
    if (!ok) {
      field.current?.focus();
      field.current?.select();
    }
  };

  return (
    <div role="group" aria-label="New token" className="mt-3 rounded-lg bg-sunken px-3.5 py-3 text-sm">
      <p className="break-words text-ink">
        <strong className="font-semibold">{made.name}</strong> is made. Copy it now: it won't be shown again.
      </p>
      <div className="mt-2 flex flex-wrap items-center gap-2">
        <input
          ref={field}
          readOnly
          aria-label="Token"
          value={made.secret}
          onFocus={(event) => event.currentTarget.select()}
          className={`${fieldClass} min-w-0 flex-1 basis-60 font-mono`}
        />
        <button
          ref={copyButton}
          type="button"
          onClick={() => void copySecret()}
          className={compactButtonClass.bordered}
        >
          {copied ? "Copied" : "Copy"}
        </button>
      </div>
      <p aria-live="polite" className="mt-1 text-xs text-ink-soft empty:hidden">
        {manual ? "Select it and copy it by hand." : null}
      </p>
      {children}
      <div className="mt-3">
        <button type="button" onClick={onDone} className={compactButtonClass.primary}>
          Done
        </button>
      </div>
    </div>
  );
}
