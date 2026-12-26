// The Tokens card on Account: the user's personal tokens for a machine with no browser or
// keychain, each with a way to revoke it, and a form that makes one and shows its secret once (ux.md, Tokens).
import { KeyRound } from "lucide-react";
import { useRef, useState, type ReactNode } from "react";

import { API_ROOT } from "../api/address";
import type { PersonalToken } from "../api/schema";
import { useMakePersonalToken, usePersonalTokens, useRevokePersonalToken } from "../api/queries/signIns";
import { compactButtonClass } from "./buttons";
import { MadeToken, MakeTokenForm, type Made } from "./NewToken";
import { ProblemText } from "./ProblemText";
import { useReturnFocus } from "./useConfirmation";
import { SavingButton } from "@grove/web-shared/ui/Saving";
import { AccountCard } from "./AccountCard";

const code = (text: string) => <code className="font-mono text-[0.92em]">{text}</code>;

/** The Tokens card: one token's Revoke confirm is open at a time, and a line says what was revoked. */
export function PersonalTokensSection() {
  const heading = useRef<HTMLHeadingElement>(null);
  const [asking, setAsking] = useState<string | null>(null);
  const [notice, setNotice] = useState<string | null>(null);
  const onAsk = (id: string) => {
    setNotice(null);
    setAsking(id);
  };
  const onCancel = () => setAsking(null);
  const onRevoked = (name: string) => {
    setAsking(null);
    setNotice(`Revoked ${name}.`);
    // The row, and the button that had focus, are gone.
    heading.current?.focus();
  };
  const tokens = usePersonalTokens();
  const revoke = useRevokePersonalToken();

  return (
    <AccountCard id="tokens" title="Tokens" heading={heading}>
      <p className="mt-1 text-sm text-ink-soft">
        For a machine with no browser or keychain, such as CI or a container: give it a token in {code("UPHEAP_TOKEN")}.
        A token can do anything you can.
      </p>
      {tokens.error && <ProblemText error={tokens.error} className="mt-3 text-overdue-ink" />}
      {tokens.data?.tokens.length === 0 && <p className="mt-3 text-sm text-ink-soft">No tokens yet.</p>}
      {tokens.data && tokens.data.tokens.length > 0 && (
        <ul className="mt-3">
          {tokens.data.tokens.map((token) => (
            <TokenRow
              key={token.id}
              token={token}
              confirming={asking === token.id}
              pending={revoke.isPending}
              error={revoke.error}
              onAsk={() => {
                revoke.reset();
                onAsk(token.id);
              }}
              onCancel={() => {
                revoke.reset();
                onCancel();
              }}
              onConfirm={() => revoke.mutate(token, { onSuccess: () => onRevoked(token.name) })}
            />
          ))}
        </ul>
      )}
      <MakeToken />
      <div role="status">{notice !== null && <p className="mt-3 text-sm text-ink-soft">{notice}</p>}</div>
    </AccountCard>
  );
}

function TokenRow({
  token,
  confirming,
  pending,
  error,
  onAsk,
  onCancel,
  onConfirm,
}: {
  token: PersonalToken;
  confirming: boolean;
  pending: boolean;
  error: Error | null;
  onAsk: () => void;
  onCancel: () => void;
  onConfirm: () => void;
}) {
  const { ref: revokeButton, returnFocus } = useReturnFocus<HTMLButtonElement>(confirming);
  const name = token.name;
  let content: ReactNode;
  if (confirming) {
    content = (
      <div
        role="group"
        aria-label="Confirm revoke"
        className="flex flex-wrap items-center gap-x-3 gap-y-2 rounded-lg bg-overdue-soft px-3.5 py-2.5 text-sm"
      >
        <p className="min-w-0 flex-1 basis-60 break-words text-overdue-ink">
          <strong className="font-semibold">Revoke {name}?</strong> Anything using it stops working at once.
        </p>
        <div className="flex items-center gap-2">
          <button
            type="button"
            onClick={() => {
              returnFocus();
              onCancel();
            }}
            disabled={pending}
            className={compactButtonClass.quiet}
          >
            Cancel
          </button>
          <SavingButton pending={pending} autoFocus onClick={onConfirm} className={compactButtonClass.danger}>
            Revoke
          </SavingButton>
        </div>
        <ProblemText error={error} className="text-overdue-ink" />
      </div>
    );
  } else {
    content = (
      <div className="flex flex-wrap items-center gap-3">
        <span aria-hidden className="grid size-9 shrink-0 place-items-center rounded-lg bg-sunken text-ink-soft">
          <KeyRound className="size-4" />
        </span>
        <div className="min-w-0 flex-1 basis-48">
          <p className="text-sm font-medium break-words text-ink">{name}</p>
          <p className="text-xs text-muted">
            Made {token.created_label} · last used {token.last_used_label ?? "never"} ·{" "}
            {token.expires_label ? `expires ${token.expires_label}` : "never expires"}
          </p>
        </div>
        <button
          ref={revokeButton}
          type="button"
          aria-label={`Revoke ${name}`}
          onClick={onAsk}
          disabled={pending}
          className={compactButtonClass.borderedDanger}
        >
          Revoke
        </button>
      </div>
    );
  }
  return <li className="border-t border-line py-3">{content}</li>;
}

/** The Make a token button, which the form replaces, and then the panel that shows the secret once. */
function MakeToken() {
  const make = useMakePersonalToken();
  const offered = usePersonalTokens().data?.expiries;
  const [open, setOpen] = useState(false);
  const [made, setMade] = useState<Made | null>(null);
  const { ref: makeButton, returnFocus } = useReturnFocus<HTMLButtonElement>(open || made !== null);

  const close = () => {
    make.reset();
    setOpen(false);
    setMade(null);
    returnFocus();
  };

  if (made)
    return (
      <MadeToken made={made} onDone={close}>
        <p className="mt-2 text-ink-soft">To use it:</p>
        <p className="mt-1 font-mono text-[0.92em] break-all text-ink">
          {`UPHEAP_SERVER=${API_ROOT} UPHEAP_TOKEN=<token> upheap item list`}
        </p>
      </MadeToken>
    );
  if (open) {
    return (
      <MakeTokenForm
        // Only what the server offers this account. The form opens from the card that reads the list, so it is loaded.
        offered={offered}
        placeholder="ci, laptop container…"
        pending={make.isPending}
        error={make.error}
        onCancel={close}
        onMake={(name, expires_in) =>
          make.mutate(
            { name, expires_in },
            {
              onSuccess: (result) => {
                setOpen(false);
                setMade({ name: result.token.name, secret: result.secret });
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
    <button
      ref={makeButton}
      type="button"
      onClick={() => {
        make.reset();
        setOpen(true);
      }}
      className={`${compactButtonClass.quiet} mt-2 -ml-3`}
    >
      Make a token
    </button>
  );
}
