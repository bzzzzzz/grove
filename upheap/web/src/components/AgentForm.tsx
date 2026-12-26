import type { FormEvent, ReactNode } from "react";
import { Button, Label, RadioGroup, TextArea, TextField } from "react-aria-components";

import { buttonPairClass, compactButtonClass, fieldLabelClass, focusClass, textAreaClass } from "./buttons";
import { PickRadio } from "./Pick";
import { Saving } from "@grove/web-shared/ui/Saving";

/** How far the agent goes, as one choice out of `choices`: each value, and the words for it. */
export function HowFar<T extends string>({
  choices,
  value,
  onChange,
}: {
  choices: readonly (readonly [T, string])[];
  value: T;
  onChange: (value: T) => void;
}) {
  return (
    <RadioGroup
      aria-label="How far"
      value={value}
      onChange={(picked) => onChange(picked as T)}
      className="flex flex-col"
    >
      {choices.map(([choice, words]) => (
        <PickRadio key={choice} value={choice} size="text-sm">
          {words}
        </PickRadio>
      ))}
    </RadioGroup>
  );
}

/**
 * A form that sends work to an agent with a line for it, whose draft the caller holds: `children`, the field, what
 * there is to say about the send (`note`) and the buttons. A `required` line can't be sent empty.
 */
export function AgentForm({
  children,
  label = "A line for the agent (optional)",
  required = false,
  line,
  onLineChange,
  note,
  sendLabel,
  pending,
  canCancel = true,
  onSend,
  onCancel,
}: {
  children: ReactNode;
  label?: string;
  required?: boolean;
  line: string;
  onLineChange: (line: string) => void;
  note?: ReactNode;
  sendLabel: string;
  pending: boolean;
  canCancel?: boolean;
  onSend: () => void;
  onCancel: () => void;
}) {
  const missing = required && line.trim() === "";
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!missing && !pending) onSend();
  };
  return (
    <form onSubmit={submit} className="flex flex-col gap-3">
      {children}
      <TextField value={line} onChange={onLineChange} isRequired={required} className="flex flex-col gap-1">
        <Label className={fieldLabelClass}>{label}</Label>
        <TextArea rows={3} className={`${textAreaClass} min-h-20`} />
      </TextField>
      {note}
      <div className={buttonPairClass}>
        <Button
          type="submit"
          isPending={pending}
          isDisabled={missing}
          className={`${compactButtonClass.primary} ${focusClass}`}
        >
          <Saving pending={pending} />
          {sendLabel}
        </Button>
        <Button onPress={onCancel} isDisabled={!canCancel} className={`${compactButtonClass.quiet} ${focusClass}`}>
          Cancel
        </Button>
      </div>
    </form>
  );
}
