import { useId, useState } from "react";
import { ToggleButton, ToggleButtonGroup, type Key } from "react-aria-components";

import type { DueInput } from "../api/schema";
import { useDueChoices } from "../api/queries/items";
import { choiceButtonClass, FieldFrame, FieldLabel, type FieldLayout } from "./ChoiceButtons";
import { SheetChoice } from "./Sheet";
import { dateInputClass } from "./DateField";

const EXACT = "exact";
const NONE = "none";

/** The date of the rough choice that `value` is, or none for an exact date and for a loose one that matches no choice. */
const roughDate = (choices: { date: string }[] | undefined, value: DueInput | null) =>
  value && !value.firm ? choices?.find((choice) => choice.date === value.date)?.date : undefined;

/** A rough choice's label. The server's is lower case, as it reads inside a sentence. */
function DueLabel({ children }: { children: string }) {
  return <span className="inline-block first-letter:uppercase">{children}</span>;
}

/** The field of an exact due date, empty until there is one. `wide` is the one of a phone's sheet. */
function ExactDate({
  value,
  onChange,
  disabled,
  wide = false,
}: {
  value: DueInput | null;
  onChange: (value: DueInput | null) => void;
  disabled?: boolean;
  wide?: boolean;
}) {
  const id = useId();
  return (
    <>
      <label htmlFor={id} className="sr-only">
        Exact due date
      </label>
      <input
        id={id}
        type="date"
        value={value?.firm ? value.date : ""}
        disabled={disabled}
        onChange={(e) => onChange(e.target.value ? { date: e.target.value, firm: true } : null)}
        className={dateInputClass(wide)}
      />
    </>
  );
}

/**
 * Picks a due time (ux.md, Due): the server's rough choices first, each a loose due time, and Exact date last,
 * the only one that opens a date field and the only one that can go overdue. Pressing the picked choice again clears
 * the due time. With `noneChoice`, as in the Add dialog, None comes first and is picked while there's no due time
 * (ux.md, Due §5). As `chips`, for the phone's Add sheet, the choices are one row that scrolls sideways,
 * named but without a label to show.
 */
export function DuePicker({
  value,
  onChange,
  disabled,
  current,
  noneChoice = false,
  layout = "stack",
}: {
  value: DueInput | null;
  onChange: (value: DueInput | null) => void;
  disabled?: boolean;
  /** How the saved due time reads now, beside the label, as a loose one picked days ago may match no choice. */
  current?: string;
  noneChoice?: boolean;
  layout?: FieldLayout | "chips";
}) {
  const choices = useDueChoices();
  const labelId = useId();
  // Exact date stays picked while its field is still empty, before there's a due time to send.
  const [exact, setExact] = useState(value?.firm ?? false);
  const picked = exact ? EXACT : (roughDate(choices.data, value) ?? (noneChoice && value === null ? NONE : null));

  const onSelectionChange = (keys: Set<Key>) => {
    const [key] = [...keys];
    if (key === EXACT) {
      setExact(true);
      onChange(value ? { date: value.date, firm: true } : null);
      return;
    }
    setExact(false);
    onChange(key === undefined || key === NONE ? null : { date: String(key), firm: false });
  };

  const chips = layout === "chips";
  const choiceClass = `${choiceButtonClass} rounded-full`;
  const label = chips ? (
    <span id={labelId} className="sr-only">
      Due
    </span>
  ) : (
    <div className="flex items-baseline gap-2">
      <FieldLabel id={labelId}>Due</FieldLabel>
      {current && <span className="text-xs text-muted">{current}</span>}
    </div>
  );

  return (
    <FieldFrame layout={chips ? "stack" : layout} label={label}>
      <ToggleButtonGroup
        aria-labelledby={labelId}
        selectionMode="single"
        selectedKeys={picked === null ? [] : [picked]}
        onSelectionChange={onSelectionChange}
        isDisabled={disabled}
        className={chips ? "-mx-4 flex gap-1.5 overflow-x-auto px-4 [scrollbar-width:none]" : "flex flex-wrap gap-1.5"}
      >
        {noneChoice && (
          <ToggleButton id={NONE} className={choiceClass}>
            None
          </ToggleButton>
        )}
        {(choices.data ?? []).map((choice) => (
          <ToggleButton key={choice.date} id={choice.date} className={choiceClass}>
            <DueLabel>{choice.label}</DueLabel>
          </ToggleButton>
        ))}
        <ToggleButton id={EXACT} className={choiceClass}>
          Exact date
        </ToggleButton>
      </ToggleButtonGroup>
      {exact && (
        <div className="flex flex-col gap-1">
          <ExactDate value={value} onChange={onChange} disabled={disabled} />
          <span className="text-xs text-muted">An exact date can become overdue.</span>
        </div>
      )}
      {choices.isError && <span className="text-xs text-overdue-ink">The rough choices didn't load.</span>}
    </FieldFrame>
  );
}

/**
 * The due picker as a phone's sheet shows it (ux.md, Phone details): the rough choices as 52 px rows
 * with a check on the picked one, Exact date with its date field, and Clear due. Picking a rough choice or clearing
 * is the whole job, so `onDone` closes the sheet then, also when the picked choice is tapped again; a date is typed
 * or picked in place.
 */
export function DueRows({
  value,
  onChange,
  onDone,
}: {
  value: DueInput | null;
  onChange: (value: DueInput | null) => void;
  onDone: () => void;
}) {
  const choices = useDueChoices();
  const noteId = useId();
  const [exact, setExact] = useState(value?.firm ?? false);
  const picked = exact ? EXACT : (roughDate(choices.data, value) ?? null);

  const onSelectionChange = (keys: Set<Key>) => {
    const [key] = [...keys];
    if (key === EXACT) {
      setExact(true);
      if (value && !value.firm) onChange({ date: value.date, firm: true });
      return;
    }
    // An empty selection is the picked choice tapped again: nothing to change.
    if (key !== undefined) {
      setExact(false);
      onChange({ date: String(key), firm: false });
    }
    if (key !== undefined || !exact) onDone();
  };

  return (
    <div className="flex flex-col gap-1">
      <ToggleButtonGroup
        aria-label="Due"
        selectionMode="single"
        orientation="vertical"
        selectedKeys={picked === null ? [] : [picked]}
        onSelectionChange={onSelectionChange}
        className="flex flex-col"
      >
        {(choices.data ?? []).map((choice) => (
          <SheetChoice key={choice.date} id={choice.date}>
            <DueLabel>{choice.label}</DueLabel>
          </SheetChoice>
        ))}
        <SheetChoice id={EXACT} note={{ id: noteId, text: "Can go overdue" }}>
          Exact date
        </SheetChoice>
      </ToggleButtonGroup>
      {exact && (
        <div className="px-3 pb-1">
          <ExactDate value={value} onChange={onChange} wide />
        </div>
      )}
      {choices.isError && <span className="px-3 text-xs text-overdue-ink">The rough choices didn't load.</span>}
      <button
        type="button"
        disabled={value === null}
        onClick={() => {
          onChange(null);
          onDone();
        }}
        className="mt-1 min-h-12 rounded-xl text-[15px] text-ink-soft hover:bg-sunken disabled:opacity-40"
      >
        Clear due
      </button>
    </div>
  );
}
