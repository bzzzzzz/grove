// The suggestion that is gone over: what it is about and why, what it would do, the person's comments, and the file.
import { pageTitleClass } from "@grove/web-shared/ui/text";
import type { ReactNode } from "react";

import type { Form, Item } from "../api";
import { Changes } from "./Changes";
import { Content } from "./Content";
import { Filing } from "./Filing";

/** Who made it, unless it was the classifier. */
const maker = (item: Item) => (item.ours || !item.by ? null : item.by);

/** What is to be known before the rest is read. */
function standing(item: Item): string {
  if (item.state === "failed") return "No answer to go by";
  if (item.form && item.form.place === null) return "No place fits it";
  return item.sure === false ? "Not sure" : "";
}

/** `children` is what the last step came to, and the steps that ask for more. */
export function Details({
  graph,
  item,
  form,
  disabled,
  onForm,
  onChange,
  children,
}: {
  graph: string;
  item: Item;
  /** The form as the person has it now. */
  form: Form | null;
  disabled: boolean;
  onForm: (form: Form) => void;
  onChange: (edit: number, value?: string) => Promise<boolean>;
  children: ReactNode;
}) {
  const { about } = item;
  const notes = [standing(item), maker(item) && `Suggested by ${maker(item)}`].filter(Boolean).join(" · ");
  return (
    <article aria-label={about?.path ?? item.title} className="@container flex flex-col gap-4">
      <header className="flex flex-col gap-1">
        <h2 className={`${pageTitleClass} break-words`}>{item.form ? (about?.path ?? item.title) : item.title}</h2>
        {notes && <p className="text-sm text-ink-soft">{notes}</p>}
      </header>
      {about?.changed && !about.gone && (
        <p className="rounded-lg bg-accent-soft px-3 py-2 text-sm text-accent-ink">
          {about.path} has changed since this was suggested.
        </p>
      )}
      <div className="grid items-start gap-6 @4xl:grid-cols-2">
        <div className="flex min-w-0 flex-col gap-4">
          {item.why && (
            <p
              className={`text-sm whitespace-pre-wrap ${item.state === "failed" ? "text-overdue-ink" : "text-ink-soft"}`}
            >
              {item.why}
            </p>
          )}
          {form ? (
            <Filing
              key={item.id}
              graph={graph}
              form={form}
              note={item.note ?? null}
              inPlace={about?.inInbox === false}
              disabled={disabled}
              onChange={onForm}
            />
          ) : (
            <Changes key={item.id} changes={item.changes} disabled={disabled} onChange={onChange} />
          )}
          {item.comments.length > 0 && (
            <ul aria-label="Your comments" className="flex flex-col gap-1 border-l-2 border-line-strong pl-3 text-sm">
              {item.comments.map((comment, index) => (
                <li key={index} className="break-words whitespace-pre-wrap text-ink-soft">
                  {comment.text}
                </li>
              ))}
            </ul>
          )}
          {children}
        </div>
        {about && !about.gone && item.revision && (
          <div className="min-w-0">
            <Content key={`${about.path}?${item.revision}`} graph={graph} path={about.path} revision={item.revision} />
          </div>
        )}
      </div>
    </article>
  );
}
