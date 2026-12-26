// Where a record goes and what it is then, edited in place: its place with the folders to make, name, type, fields and
// the links to it.
import { Button } from "@grove/web-shared/Button";
import { useQuery } from "@tanstack/react-query";
import { useId, useState, type ReactNode } from "react";

import { choicesQuery, type Form } from "../api";
import { declaredAt, newFolders } from "../declared";
import { FieldInput, RECORDS } from "./FieldInput";
import { FIELD } from "./look";

/** Shown apart from the other fields, whether or not it is there: it is what a capture is found by later. */
const DESCRIPTION = "description";

function Row({ label, more, children }: { label: string; more?: ReactNode; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-1 sm:flex-row sm:gap-3">
      <span className="shrink-0 text-xs break-words text-muted sm:w-28 sm:pt-2.5">{label}</span>
      <div className="flex min-w-0 flex-1 items-start gap-2">
        <div className="flex min-w-0 flex-1 flex-col gap-1">{children}</div>
        {more}
      </div>
    </div>
  );
}

function TakeOut({ label, disabled, onClick }: { label: string; disabled: boolean; onClick: () => void }) {
  return (
    <button
      type="button"
      aria-label={label}
      title={label}
      disabled={disabled}
      onClick={onClick}
      className="grid size-9 shrink-0 place-items-center rounded-lg text-muted hover:bg-line/60 hover:text-ink disabled:opacity-50 pointer-coarse:size-11"
    >
      ×
    </button>
  );
}

export function Filing({
  graph,
  form,
  note,
  inPlace,
  disabled,
  onChange,
}: {
  graph: string;
  form: Form;
  /** What the person wrote about the capture. */
  note: string | null;
  /** It is where it belongs already, so the place isn't in question. */
  inPlace: boolean;
  disabled: boolean;
  onChange: (form: Form) => void;
}) {
  const { data: choices, isPending } = useQuery(choicesQuery(graph));
  /** Fields added here that have no value yet, which a form doesn't hold. */
  const [added, setAdded] = useState<string[]>([]);
  const places = useId();
  const { types, fields: free } = declaredAt(choices, form.place);
  const ofType = form.type === null ? {} : (types[form.type]?.fields ?? {});
  const declared = { ...free, ...ofType };

  const change = (changes: Partial<Form>) => onChange({ ...form, ...changes });
  const goTo = (written: string) => {
    const place = written === "" ? null : written;
    const folders = newFolders(choices, place).map(
      (path) => form.folders.find((folder) => folder.path === path) ?? { path, description: null },
    );
    change({ place, folders });
  };
  const setField = (name: string, value: unknown) => change({ fields: { ...form.fields, [name]: value } });
  const dropField = (name: string) => {
    const fields = Object.fromEntries(Object.entries(form.fields).filter(([one]) => one !== name));
    setAdded(added.filter((one) => one !== name));
    change({ fields });
  };

  const shown = [...new Set([...Object.keys(form.fields), ...added])].filter((name) => name !== DESCRIPTION);
  const toAdd = Object.keys(declared).filter((name) => name !== DESCRIPTION && !shown.includes(name));
  const description = form.fields[DESCRIPTION];
  return (
    <div role="group" aria-label="Suggestion" className="flex flex-col gap-3">
      <datalist id={places}>
        {choices?.places.map(({ path }) => (
          <option key={path} value={path} />
        ))}
      </datalist>
      <datalist id={RECORDS}>
        {choices?.records.map((path) => (
          <option key={path} value={path} />
        ))}
      </datalist>
      {!inPlace && (
        <Row label="Goes in">
          <input
            aria-label="Goes in"
            list={places}
            value={form.place ?? ""}
            placeholder="No place fits yet. Choose a folder, or write a new one"
            // Which folders are new is told by those that are there.
            disabled={disabled || isPending}
            onChange={(event) => goTo(event.target.value)}
            className={FIELD}
          />
          {form.folders.map((folder, index) => (
            <div key={folder.path} className="flex flex-col gap-1 rounded-lg bg-accent-soft px-2.5 py-2 text-sm">
              <span className="break-words text-accent-ink">
                Adds the folder <strong className="font-semibold">{folder.path}</strong>
              </span>
              <input
                aria-label={`What ${folder.path} is for`}
                value={folder.description ?? ""}
                placeholder="What it is for"
                disabled={disabled}
                onChange={(event) =>
                  change({ folders: form.folders.with(index, { ...folder, description: event.target.value || null }) })
                }
                className={FIELD}
              />
            </div>
          ))}
        </Row>
      )}
      <Row label="Name">
        <input
          aria-label="Name"
          value={form.name}
          disabled={disabled}
          onChange={(event) => change({ name: event.target.value })}
          className={FIELD}
        />
      </Row>
      <Row label="Description">
        <FieldInput
          label="Description"
          decl={{ kind: "text" }}
          value={description ?? ""}
          disabled={disabled}
          onChange={(value) => (value === "" ? dropField(DESCRIPTION) : setField(DESCRIPTION, value))}
        />
        {note && note !== description && <span className="text-xs break-words text-muted">You wrote: {note}</span>}
      </Row>
      <Row label="Type">
        <select
          aria-label="Type"
          value={form.type ?? ""}
          disabled={disabled}
          onChange={(event) => change({ type: event.target.value || null })}
          className={FIELD}
        >
          <option value="">no type</option>
          {form.type !== null && !(form.type in types) && <option>{form.type}</option>}
          {Object.keys(types).map((name) => (
            <option key={name}>{name}</option>
          ))}
        </select>
      </Row>
      {shown.map((name) => (
        <Row
          key={name}
          label={name}
          more={<TakeOut label={`Take out ${name}`} disabled={disabled} onClick={() => dropField(name)} />}
        >
          <FieldInput
            label={name}
            decl={declared[name]}
            value={form.fields[name] ?? ""}
            disabled={disabled}
            onChange={(value) => setField(name, value)}
          />
        </Row>
      ))}
      {toAdd.length > 0 && (
        <Row label="">
          <select
            aria-label="Add a field"
            value=""
            disabled={disabled}
            onChange={(event) => {
              const name = event.target.value;
              setAdded([...added, name]);
              // A list of two has one picked from the start.
              if (declared[name]?.kind === "boolean" && !declared[name].many) setField(name, true);
            }}
            className={`${FIELD} text-muted`}
          >
            <option value="">Add a field…</option>
            {toAdd.map((name) => (
              <option key={name}>{name}</option>
            ))}
          </select>
        </Row>
      )}
      <Row label="Linked from">
        {form.links.map((link, index) => (
          <div key={index} className="flex items-start gap-2">
            <div className="flex min-w-0 flex-1 flex-col gap-1">
              <input
                aria-label={`Linked from ${index + 1}`}
                list={RECORDS}
                value={link.from}
                placeholder="A record's path"
                disabled={disabled}
                onChange={(event) => change({ links: form.links.with(index, { ...link, from: event.target.value }) })}
                className={FIELD}
              />
              <input
                aria-label={`Why ${index + 1}`}
                value={link.note ?? ""}
                placeholder="Why, as the link's note"
                disabled={disabled}
                onChange={(event) =>
                  change({ links: form.links.with(index, { ...link, note: event.target.value || null }) })
                }
                className={FIELD}
              />
            </div>
            <TakeOut
              label={`Take out the link from ${link.from || "nowhere"}`}
              disabled={disabled}
              onClick={() => change({ links: form.links.toSpliced(index, 1) })}
            />
          </div>
        ))}
        <Button
          small
          disabled={disabled}
          className="self-start"
          onClick={() => change({ links: [...form.links, { from: "", note: null }] })}
        >
          Add a link
        </Button>
      </Row>
    </div>
  );
}
