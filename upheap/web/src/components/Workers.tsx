// Workers on the Agents page (ux.md, Agents): letting one in, making a token for one that starts with nobody there, and
// what each agent's worker says of itself, with Sign out.
import { Link } from "@tanstack/react-router";
import { useState } from "react";

import type { Agent, AgentWorker, SignedOutOf } from "../api/schema";
import { useMakeWorkerToken, useSignWorkerOut, useWorkerTokenExpiries } from "../api/queries/workers";
import { compactButtonClass } from "./buttons";
import { InlineConfirm } from "./InlineConfirm";
import { failedToast } from "./itemProblems";
import { MadeToken, MakeTokenForm, type Made } from "./NewToken";
import { useToast } from "./UndoToast";
import { useConfirmation, useReturnFocus } from "./useConfirmation";
import { listOf } from "./words";

/** Let a worker in, which has a page of its own, and Make a token, whose form takes the buttons' place. */
export function AddWorker() {
  const make = useMakeWorkerToken();
  const [open, setOpen] = useState(false);
  const offered = useWorkerTokenExpiries().data?.expiries;
  const [made, setMade] = useState<Made | null>(null);
  const { ref: makeButton, returnFocus } = useReturnFocus<HTMLButtonElement>(open || made !== null);
  const close = () => {
    make.reset();
    setOpen(false);
    setMade(null);
    returnFocus();
  };

  if (made) {
    return (
      <MadeToken made={made} onDone={close}>
        <p className="mt-2 text-ink-soft">
          Give it to the worker as a secret of its container, with the address of this computer that your other devices
          use. It only takes work from your heaps, and Sign out, on the agent of this name, ends it.
        </p>
        <p className="mt-1 font-mono text-[0.92em] break-all text-ink">
          {"UPHEAP_SERVER=https://<address> UPHEAP_TOKEN=<token> upheap work run"}
        </p>
      </MadeToken>
    );
  }
  if (open) {
    return (
      <MakeTokenForm
        offered={offered}
        placeholder="build-box, nightly…"
        pending={make.isPending}
        error={make.error}
        onCancel={close}
        onMake={(name, expires_in) =>
          make.mutate(
            { name, expires_in },
            {
              onSuccess: (result) => {
                setOpen(false);
                setMade({ name: result.name, secret: result.secret });
                // The answer, with the secret, is dropped from the mutation as the secret moves to state.
                make.reset();
              },
            },
          )
        }
      />
    );
  }
  return (
    <div className="flex flex-wrap items-center gap-2">
      <Link to="/let-in-worker" className={compactButtonClass.bordered}>
        Let a worker in
      </Link>
      <button ref={makeButton} type="button" onClick={() => setOpen(true)} className={compactButtonClass.quiet}>
        Make a token
      </button>
    </div>
  );
}

const SIGN_INS: Record<SignedOutOf, string> = { github: "GitHub", claude: "Claude", copilot: "Copilot" };

/** Beside the agent's name: since when its worker is let in, and when it was last heard from. */
export const workerSummary = (worker: AgentWorker) => `let in ${worker.since_label}, heard from ${worker.heard_label}`;

/** Why a worker takes no work, in amber under the agent's name, folded or not: its machine lost a sign-in. */
export function WorkerSignedOut({ worker }: { worker: AgentWorker }) {
  if (worker.signed_out_of.length === 0) return null;
  return (
    <p className="flex w-fit items-baseline gap-1.5 rounded-lg border border-accent/40 bg-accent-soft px-2.5 py-1.5 text-[13px] text-accent-ink sm:ml-[22px] max-sm:w-full max-sm:text-sm">
      <span aria-hidden="true" className="size-[7px] flex-none -translate-y-px rounded-full bg-accent" />
      <span className="min-w-0 break-words">
        Its machine is signed out of {listOf(worker.signed_out_of.map((of) => SIGN_INS[of]))}. It takes work again once
        you sign in there.
      </span>
    </p>
  );
}

/** The agent's worker: when its token ends, whether its `upheap` is another version than the server's, and Sign out. */
export function WorkerLine({ agent, worker }: { agent: Agent; worker: AgentWorker }) {
  const signOut = useSignWorkerOut();
  const setToast = useToast();
  const { confirming, ask, cancel, buttonRef } = useConfirmation();
  const confirm = () =>
    signOut.mutateAsync(agent.name).then(
      () => setToast({ message: `${agent.name} is signed out.` }),
      (error: Error) => setToast(failedToast(error)),
    );
  return (
    <div className="flex flex-col gap-2">
      <div className="flex flex-wrap items-center justify-between gap-x-3 gap-y-1">
        <p className="min-w-0 break-words">
          A worker is let in under this name
          {worker.expires_label && `, with a token that ends ${worker.expires_label}`}.
          {worker.other_version &&
            ` It runs upheap ${worker.other_version}, another version than this one: update it there, then start it again.`}
        </p>
        <button
          ref={buttonRef}
          type="button"
          onClick={ask}
          aria-label={`Sign out ${agent.name}`}
          className={compactButtonClass.bordered}
        >
          Sign out
        </button>
      </div>
      {confirming && (
        <InlineConfirm
          question={`Sign out ${agent.name}? What it works on stops, and it takes no work until it is let in again.`}
          confirmLabel="Sign out"
          pending={signOut.isPending}
          error={null}
          onConfirm={() => void confirm()}
          onCancel={cancel}
        />
      )}
    </div>
  );
}
