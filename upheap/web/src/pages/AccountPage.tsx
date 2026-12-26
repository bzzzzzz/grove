import { THEMES } from "@grove/web-shared/theme";
import { useNavigate } from "@tanstack/react-router";
import { useId } from "react";
import { ToggleButton, ToggleButtonGroup } from "react-aria-components";

import type { ItemOpening } from "../api/schema";
import { useSignOut } from "../api/queries/auth";
import { useMe, useSetItemOpening, useUpdateMe } from "../api/queries/me";
import { AccountCard } from "../components/AccountCard";
import { HistoryCard } from "../components/AccountHistory";
import { compactButtonClass } from "../components/buttons";
import { choiceButtonClass } from "../components/ChoiceButtons";
import { NameForm, type NameFormClasses } from "../components/NameForm";
import { ProblemText } from "../components/ProblemText";
import { PersonalTokensSection } from "../components/PersonalTokens";
import { useTheme } from "../components/theme";
import { Saving } from "../components/Saving";

/** The display name form in the design tokens, its buttons the size of the Your data confirm's. */
const nameFormClasses: NameFormClasses = {
  input: "rounded-lg border border-line bg-surface px-2.5 py-2 text-sm text-ink pointer-coarse:min-h-11",
  save: compactButtonClass.primary,
  cancel: compactButtonClass.quiet,
  problem: "text-overdue-ink",
};

const itemOpenings: readonly { id: ItemOpening; label: string }[] = [
  { id: "pane", label: "Beside the list" },
  { id: "full_screen", label: "Full screen" },
];

/**
 * The signed-in user's display name, their email address, this browser's theme, how items open,
 * their personal tokens, and the history of their account.
 * Sign out is here rather than in the navigation, at the bottom.
 */
export function AccountPage() {
  const { data: me } = useMe();
  const update = useUpdateMe();
  const signOut = useSignOut();
  const navigate = useNavigate();
  if (!me) return null;

  const { user } = me;
  return (
    <main>
      <h1 className="mt-6 mb-4 text-[22px] font-semibold tracking-[-0.015em]">Account</h1>
      <div className="flex flex-col gap-6">
        <AccountCard id="profile" title="Profile">
          <dl className="mt-4 flex flex-col gap-4">
            <div>
              <dt className="mb-1.5 text-sm font-medium text-ink">Display name</dt>
              <dd className="flex">
                <NameForm
                  label="Display name"
                  value={user.display_name}
                  pending={update.isPending}
                  error={update.error}
                  onSave={(display_name) => update.mutate({ user, display_name })}
                  classes={nameFormClasses}
                />
              </dd>
            </div>
            <div>
              <dt className="mb-1 text-sm font-medium text-ink">Email</dt>
              <dd className="text-sm break-words text-ink-soft">{user.email}</dd>
            </div>
          </dl>
        </AccountCard>
        <AppearanceSection itemOpening={me.item_opening} />
        <PersonalTokensSection />
        <HistoryCard />
        {me.allowed_actions.includes("sign_out") && (
          <div className="flex flex-wrap items-center gap-3">
            <button
              type="button"
              disabled={signOut.isPending}
              aria-busy={signOut.isPending || undefined}
              onClick={() => signOut.mutate(undefined, { onSuccess: () => void navigate({ to: "/signed-out" }) })}
              className={compactButtonClass.borderedDanger}
            >
              <Saving pending={signOut.isPending} />
              Sign out
            </button>
            <ProblemText error={signOut.error} className="text-overdue-ink" />
          </div>
        )}
      </div>
    </main>
  );
}

/**
 * The theme for this browser, and how items open, which the account keeps on the server. System is the way back to no
 * theme picked.
 */
function AppearanceSection({ itemOpening }: { itemOpening: ItemOpening }) {
  const [theme, setTheme] = useTheme();
  const setItemOpening = useSetItemOpening();
  return (
    <AccountCard id="appearance" title="Appearance">
      <PickOne
        label="Theme"
        hint="System follows your device. Kept in this browser only."
        options={THEMES}
        value={theme}
        onChange={setTheme}
      />
      <PickOne
        label="Open items"
        hint="On a tablet or a wide screen. A phone always shows the item as a sheet."
        options={itemOpenings}
        value={itemOpening}
        onChange={(opening) => setItemOpening.mutate(opening)}
        error={setItemOpening.error}
      />
    </AccountCard>
  );
}

/**
 * One value out of a few, which always has one: unlike ChoiceButtons, pressing the picked button again keeps it.
 */
function PickOne<T extends string>({
  label,
  hint,
  options,
  value,
  onChange,
  error = null,
}: {
  label: string;
  hint: string;
  options: readonly { id: T; label: string }[];
  value: T;
  onChange: (value: T) => void;
  error?: Error | null;
}) {
  const labelId = useId();
  const hintId = useId();
  return (
    <div className="mt-4 flex flex-col gap-1.5">
      <span id={labelId} className="text-sm font-medium text-ink">
        {label}
      </span>
      <ToggleButtonGroup
        aria-labelledby={labelId}
        selectionMode="single"
        disallowEmptySelection
        selectedKeys={[value]}
        onSelectionChange={(keys) => {
          const [picked] = [...keys];
          if (picked !== undefined) onChange(String(picked) as T);
        }}
        className="grid max-w-xs auto-cols-fr grid-flow-col gap-1"
      >
        {options.map((option) => (
          <ToggleButton
            key={option.id}
            id={option.id}
            // On each button: the group passes no `aria-describedby` on.
            aria-describedby={hintId}
            className={`${choiceButtonClass} rounded-lg`}
          >
            {option.label}
          </ToggleButton>
        ))}
      </ToggleButtonGroup>
      <span id={hintId} className="text-xs text-muted">
        {hint}
      </span>
      <ProblemText error={error} className="text-overdue-ink" />
    </div>
  );
}
