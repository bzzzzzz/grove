import { Centred } from "@grove/web-shared/ui/states";
import { Link } from "@tanstack/react-router";
import { useEffect, useRef, useState, type FormEvent } from "react";

import { ApiProblem, isNotFound } from "../api/client";
import type { WaitingWorker } from "../api/schema";
import { useLetWorkerIn, useWaitingWorker } from "../api/queries/workers";
import { compactButtonClass, textLinkClass } from "../components/buttons";
import { Field } from "../components/Field";
import { InlineError } from "../components/ErrorText";
import { ProblemText } from "../components/ProblemText";
import { SavingButton } from "@grove/web-shared/ui/Saving";
import { pageSubtitleClass, pageTitleClass } from "../components/sectionHeading";
import { listOf } from "../components/words";

/**
 * Letting a worker in (ux.md, Agents): the person brings the code that the worker shows, by its link, which only fills
 * the code in, or by typing it. The page then says which worker that is, and Let in lets it in. It never says who else
 * asks, so a worker that nobody started can't be let in by mistake.
 */
export function LetInWorkerPage({ code, onCode }: { code: string; onCode: (code: string) => void }) {
  const [draft, setDraft] = useState(code);
  const [letIn, setLetIn] = useState<string | null>(null);
  const waiting = useWaitingWorker(letIn === null ? code : "");
  const submit = (event: FormEvent<HTMLFormElement>) => {
    event.preventDefault();
    const typed = draft.trim();
    if (typed === "") return;
    // The same code again is asked for again: the worker may have shown it only just now.
    if (typed === code) void waiting.refetch();
    else onCode(typed);
  };

  return (
    <main className="flex max-w-[520px] flex-col gap-4 text-sm max-sm:text-[15px]">
      <div className="mt-6 flex flex-col gap-1">
        <h1 className={pageTitleClass}>Let a worker in</h1>
        <p className={pageSubtitleClass}>
          A worker shows a code when it starts, with <code className="font-mono">upheap work run</code>.
        </p>
      </div>
      {letIn !== null ? (
        <LetIn name={letIn} />
      ) : waiting.data ? (
        <Asks key={code} code={code} worker={waiting.data} onLetIn={setLetIn} onOther={() => onCode("")} />
      ) : waiting.isLoading ? (
        <Centred>Loading…</Centred>
      ) : (
        <form onSubmit={submit} className="flex flex-col gap-3">
          <Field
            label="Code"
            value={draft}
            onChange={setDraft}
            placeholder="KTRW-4821"
            autoFocus
            autoCapitalize="characters"
            autoComplete="off"
            autoCorrect="off"
            spellCheck={false}
            {...(code !== "" &&
              isNotFound(waiting.error) && {
                error: "No worker waits with this code. A code lasts ten minutes: use the one the worker shows now.",
              })}
          />
          {waiting.error && !isNotFound(waiting.error) && (
            <InlineError error={waiting.error} message={waiting.error.message} />
          )}
          <SavingButton
            type="submit"
            pending={waiting.isFetching}
            disabled={draft.trim() === ""}
            className={`${compactButtonClass.primary} self-start`}
          >
            Go on
          </SavingButton>
        </form>
      )}
    </main>
  );
}

/** The worker that shows the code, and Let in. */
function Asks({
  code,
  worker,
  onLetIn,
  onOther,
}: {
  code: string;
  worker: WaitingWorker;
  onLetIn: (name: string) => void;
  onOther: () => void;
}) {
  const letIn = useLetWorkerIn();
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => heading.current?.focus(), []);
  const names = worker.heaps.map((heap) => heap.name);
  const gone = letIn.error instanceof ApiProblem && isNotFound(letIn.error);
  return (
    <section aria-labelledby="worker" className="flex flex-col gap-3 rounded-xl border border-line bg-surface p-5">
      <h2 id="worker" ref={heading} tabIndex={-1} className="text-base font-semibold break-words outline-none">
        {worker.name}
      </h2>
      <p className="text-ink-soft">
        Asked {worker.asked_label}. Go on only if you just started it and it shows this code:{" "}
        <strong className="font-mono font-semibold text-ink uppercase">{code}</strong>
      </p>
      <p>
        {names.length > 0
          ? `It takes work from ${listOf(names)}.`
          : "It has no heaps to take work from yet: add them on the Agents page."}
      </p>
      {worker.reaches_everything && (
        <p className="text-accent-ink">
          Its agents can read all of your heaps, as a heap it takes work from is at the top of them.
        </p>
      )}
      {worker.replaces && (
        <p className="text-accent-ink">A worker of this name is let in already. Letting this one in signs it out.</p>
      )}
      <div className="flex flex-wrap items-center gap-2">
        <SavingButton
          pending={letIn.isPending}
          onClick={() => letIn.mutate(code, { onSuccess: () => onLetIn(worker.name) })}
          className={compactButtonClass.primary}
        >
          Let in
        </SavingButton>
        <button type="button" disabled={letIn.isPending} onClick={onOther} className={compactButtonClass.quiet}>
          Use another code
        </button>
        {gone ? (
          <p role="alert" className="basis-full text-overdue-ink">
            This code no longer works. Use the one the worker shows now.
          </p>
        ) : (
          <ProblemText error={letIn.error} className="text-overdue-ink" />
        )}
      </div>
    </section>
  );
}

/** After Let in: the worker goes on by itself. */
function LetIn({ name }: { name: string }) {
  const line = useRef<HTMLParagraphElement>(null);
  useEffect(() => line.current?.focus(), []);
  return (
    <p ref={line} tabIndex={-1} role="status" className="outline-none">
      {name} is let in, and starts within a few seconds. You see what it does, and can sign it out, on{" "}
      <Link to="/agents" className={textLinkClass}>
        Agents
      </Link>
      .
    </p>
  );
}
