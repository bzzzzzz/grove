import { Link, useNavigate } from "@tanstack/react-router";
import { useState } from "react";

import type { Me } from "../api/schema";
import { useMe } from "../api/queries/me";
import { useCreateTeam } from "../api/queries/teams";
import { compactButtonClass } from "../components/buttons";
import { NameAndLinkForm } from "../components/NameAndLinkForm";
import { useReturnFocus } from "../components/useConfirmation";
import { teamName } from "../components/teamName";
import { plural } from "../components/words";
import { pageTitleClass, pageSubtitleClass } from "../components/sectionHeading";

/** The caller's teams, and Create team, which opens a form for a new one (S-teams, WideTeams). */
export function TeamsPage() {
  const { data: me } = useMe();
  const [creating, setCreating] = useState(false);
  // Focus was in the form; it goes back to what opened it.
  const { ref: createButton, returnFocus } = useReturnFocus<HTMLButtonElement>(creating);
  if (!me) return null;

  const close = () => {
    returnFocus();
    setCreating(false);
  };

  return (
    <main className="flex flex-col gap-3.5 text-sm max-sm:text-[15px]">
      <div className="mt-6 flex items-end gap-3">
        <div className="flex min-w-0 flex-1 flex-col gap-1">
          <h1 className={pageTitleClass}>Teams</h1>
          <p className={pageSubtitleClass}>A team groups your heaps.</p>
        </div>
        {me.allowed_actions.includes("create_team") && (
          <button
            ref={createButton}
            type="button"
            aria-expanded={creating}
            onClick={() => setCreating(true)}
            className={`${compactButtonClass.primary} shrink-0 max-sm:min-h-11`}
          >
            + Create team
          </button>
        )}
      </div>
      {creating && <CreateTeamForm onClose={close} />}
      {me.teams.length > 0 && (
        <ul className="divide-y divide-line rounded-xl border border-line bg-surface p-1">
          {me.teams.map((team) => (
            <TeamRow key={team.id} team={team} label={teamName(team, me)} several={me.teams.length > 1} />
          ))}
        </ul>
      )}
    </main>
  );
}

const rowLinkClass =
  "flex shrink-0 items-center rounded-lg px-2 py-1 text-[13px] text-ink-soft hover:bg-sunken hover:text-ink max-sm:min-h-11 max-sm:px-3";

/** "Only you · 1 heap" for a personal team, otherwise "2 heaps". */
function TeamRow({ team, label, several }: { team: Me["teams"][number]; label: string; several: boolean }) {
  return (
    <li className="flex items-center gap-3 px-2 py-2.5 max-sm:min-h-13 max-sm:py-1">
      <div className="flex min-w-0 flex-1 flex-col gap-0.5 sm:flex-row sm:items-center sm:gap-3">
        <span className="min-w-0 font-medium break-words sm:flex-1">{label}</span>
        <span className="text-[13px] text-muted">
          {team.personal ? "Only you · " : ""}
          {plural(team.heaps.length, "heap")}
        </span>
      </div>
      {several && (
        <Link to="/all" search={{ team: team.slug }} aria-label={`All items in ${label}`} className={rowLinkClass}>
          All items
        </Link>
      )}
      <Link to="/teams/$team" params={{ team: team.slug }} aria-label={`Open ${label}`} className={rowLinkClass}>
        Open
      </Link>
    </li>
  );
}

/**
 * Name and Link name for a new team. The server makes the link name from the name when it's left out, so the note
 * names the link only once one is typed.
 */
function CreateTeamForm({ onClose }: { onClose: () => void }) {
  const create = useCreateTeam();
  const navigate = useNavigate();

  return (
    <NameAndLinkForm
      label="Create a team"
      nameLabel="Name"
      submitLabel="Create"
      create={create}
      note={(slug) => `/teams/${slug}`}
      onDone={(team) => void navigate({ to: "/teams/$team", params: { team: team.slug } })}
      onClose={onClose}
    />
  );
}
