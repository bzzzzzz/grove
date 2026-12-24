import { Link, useNavigate } from "@tanstack/react-router";
import { ChevronRight, Ellipsis } from "lucide-react";
import { useState, type FormEvent, type Ref } from "react";
import { Button, Menu, MenuTrigger } from "react-aria-components";

import { isNotFound } from "../api/client";
import type { Heap, Team } from "../api/schema";
import { useCreateHeap, useUpdateHeap } from "../api/queries/heaps";
import { useTeamTags } from "../api/queries/tags";
import { useTeam, useUpdateTeam } from "../api/queries/teams";
import { useArchiveHeap } from "../components/archiveHeap";
import { AuditHistory } from "../components/AuditHistory";
import { compactButtonClass } from "../components/buttons";
import { Field } from "../components/Field";
import { PHONE, useMedia } from "../components/media";
import { MenuEntry, MenuPopover } from "../components/Menu";
import { NameForm, type NameFormClasses } from "../components/NameForm";
import { NewHeapLink } from "../components/NewHeapLink";
import { useNameAndLinkFields } from "../components/useNameAndLinkFields";
import { ProblemText } from "../components/ProblemText";
import { useReturnFocus } from "../components/useConfirmation";
import { useTeamName } from "../components/teamName";
import { NewTagForm, TagRow, tagCardClass, type TagSettings } from "./TagSettings";
import { cardClass, moreButtonClass, sectionTitleClass } from "./teamStyles";
import { TeamNotFound } from "../components/NotFound";
import { RequestId } from "../components/RequestId";
import { Saving } from "../components/Saving";

/** Name and link name forms in the design tokens, as on Account. */
const nameFormClasses: NameFormClasses = {
  input: "rounded-lg border border-line-strong bg-surface px-2.5 py-1.5 text-sm text-ink pointer-coarse:min-h-11",
  save: compactButtonClass.primary,
  cancel: compactButtonClass.quiet,
  problem: "text-overdue-ink",
};

/**
 * A team's heaps and tags, by its slug `team` (S-team: WideTeam, PhoneTeam). What each person can change comes from
 * `allowed_actions`, so a personal team shows no link name and no Rename.
 */
export function TeamPage({ team: slug }: { team: string }) {
  const team = useTeam(slug);
  const phone = useMedia(PHONE);

  if (team.isPending) {
    return <p className="py-16 text-center text-muted">Loading…</p>;
  }
  if (team.isError) {
    if (isNotFound(team.error)) return <TeamNotFound />;
    return (
      <>
        <p role="alert" className="py-16 text-center text-overdue-ink">
          {team.error.message}
        </p>
        <RequestId error={team.error} className="justify-center" />
      </>
    );
  }

  const data = team.data;
  return (
    <main className="flex flex-col gap-7 pt-6 text-sm max-sm:gap-6 max-sm:pt-2 max-sm:text-[15px]">
      <TeamHeader team={data} />
      <HeapsSection team={data} phone={phone} />
      <TagsSection team={data} />
    </main>
  );
}

type TeamEdit = "name" | "slug";

/**
 * "Teams", the name and what a team is. Rename, Link name and Activity are rarer, so they
 * sit under the ⋯ by the name; the name and link name are edited in place when chosen.
 */
function TeamHeader({ team }: { team: Team }) {
  const label = useTeamName(team);
  const update = useUpdateTeam();
  const navigate = useNavigate();
  const [editing, setEditing] = useState<TeamEdit | null>(null);
  const can = (action: Team["allowed_actions"][number]) => team.allowed_actions.includes(action);
  // After Save, Cancel or Escape, focus goes back to the ⋯ the editor came from.
  const { ref: moreButton, returnFocus } = useReturnFocus<HTMLButtonElement>(editing !== null);
  const close = () => {
    returnFocus();
    setEditing(null);
    update.reset();
  };

  const act = (key: string | number) => {
    if (key === "rename" || key === "slug") setEditing(key === "rename" ? "name" : "slug");
    if (key === "activity") void navigate({ to: "/teams/$team/activity", params: { team: team.slug } });
  };

  return (
    <div className="flex flex-col gap-0.5">
      <p className="text-xs text-muted">
        <Link to="/teams" className="text-ink-soft hover:text-ink hover:underline">
          Teams
        </Link>
        {team.personal ? " · your personal team" : ""}
      </p>
      <div className="flex min-h-9 items-center gap-1.5">
        {editing === "name" ? (
          <>
            <h1 className="sr-only">{team.name}</h1>
            <NameForm
              label="Team name"
              value={team.name}
              pending={update.isPending}
              error={update.error}
              onSave={(name) => update.mutate({ team, patch: { name } }, { onSuccess: close })}
              onCancel={close}
              autoFocus
              classes={nameFormClasses}
              className="text-base font-semibold"
            />
          </>
        ) : (
          <h1 className="min-w-0 text-[22px] font-semibold tracking-[-0.015em] break-words">{label}</h1>
        )}
        {editing === null && (
          <MenuTrigger>
            <Button ref={moreButton} aria-label={`More for ${label}`} className={moreButtonClass}>
              <Ellipsis aria-hidden="true" className="size-4" />
            </Button>
            <MenuPopover placement="bottom start">
              <Menu aria-label={`More for ${label}`} className="outline-none" onAction={act}>
                {can("rename") ? <MenuEntry id="rename">Rename</MenuEntry> : null}
                {can("change_slug") ? <MenuEntry id="slug">Link name</MenuEntry> : null}
                <MenuEntry id="activity">Activity</MenuEntry>
              </Menu>
            </MenuPopover>
          </MenuTrigger>
        )}
      </div>
      {editing === "slug" && (
        <div className="flex items-center gap-1.5 text-sm text-muted">
          <span aria-hidden="true">/teams/</span>
          <NameForm
            label="Team link name"
            value={team.slug}
            maxLength={39}
            pending={update.isPending}
            error={update.error}
            onSave={(slug) => update.mutate({ team, patch: { slug: slug.trim() } }, { onSuccess: close })}
            onCancel={close}
            autoFocus
            classes={nameFormClasses}
          />
        </div>
      )}
      <p className="mt-1 text-[13px] text-ink-soft max-sm:text-sm">
        {team.personal
          ? "It's yours alone, and its link uses your username."
          : "A team groups heaps, and its tags are used in every one of them."}
      </p>
    </div>
  );
}

function HeapsSection({ team, phone }: { team: Team; phone: boolean }) {
  const [adding, setAdding] = useState(false);
  const { ref: newButton, returnFocus } = useReturnFocus<HTMLButtonElement>(adding);
  const close = () => {
    returnFocus();
    setAdding(false);
  };

  return (
    <section aria-labelledby="team-heaps" className="flex flex-col gap-2 max-sm:gap-2.5">
      <div className="flex items-center gap-3">
        <h2 id="team-heaps" className={sectionTitleClass}>
          Heaps
        </h2>
        {team.allowed_actions.includes("create_heap") && (
          <button
            ref={newButton}
            type="button"
            aria-expanded={adding}
            onClick={() => setAdding(true)}
            className={`${compactButtonClass.primary} py-1.5 text-[13px] max-sm:min-h-10 max-sm:rounded-[10px] max-sm:text-sm`}
          >
            + New heap
          </button>
        )}
      </div>
      {adding && <NewHeapForm team={team.slug} onClose={close} />}
      {team.heaps.length === 0 ? (
        <p className="text-sm text-muted">This team has no heaps yet.</p>
      ) : (
        <ul className={cardClass}>
          {team.heaps.map((heap) => (
            <HeapRow key={heap.id} team={team.slug} heap={heap} phone={phone} />
          ))}
        </ul>
      )}
    </section>
  );
}

/**
 * Name and Link name for a new heap, as Create team has them. The server makes the link name from the name when it's
 * left out, so the new link shows only once one is typed.
 */
function NewHeapForm({ team, onClose }: { team: string; onClose: () => void }) {
  const create = useCreateHeap(team);
  const { formRef, field, name, slug, otherError } = useNameAndLinkFields(create);

  const submit = (event: FormEvent) => {
    event.preventDefault();
    create.mutate({ name, ...(slug !== "" && { slug }) }, { onSuccess: onClose });
  };

  return (
    <form
      ref={formRef}
      aria-label="New heap"
      onSubmit={submit}
      onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.preventDefault();
          onClose();
        }
      }}
      noValidate
      className="flex flex-col gap-2.5 rounded-xl border border-line bg-surface p-3.5 focus-within:border-accent focus-within:ring-[3px] focus-within:ring-accent-soft"
    >
      <div className="flex flex-wrap gap-2.5">
        <div className="min-w-0 flex-[1_1_200px]">
          <Field label="New heap name" {...field("name")} autoFocus autoComplete="off" maxLength={100} />
        </div>
        <div className="min-w-0 flex-[1_1_160px]">
          <Field
            label="Link name"
            {...field("slug")}
            autoComplete="off"
            autoCapitalize="none"
            autoCorrect="off"
            spellCheck={false}
            maxLength={39}
          />
        </div>
      </div>
      {otherError && <ProblemText error={otherError} className="text-overdue-ink" />}
      <div className="flex flex-wrap items-center gap-2.5">
        <span className="min-w-0 flex-1 text-xs break-words text-muted max-sm:basis-full max-sm:text-[13px]">
          {slug !== "" && <NewHeapLink team={team} slug={slug} />}
        </span>
        <button
          type="button"
          onClick={onClose}
          className={`${compactButtonClass.quiet} max-sm:ml-auto max-sm:min-h-11`}
        >
          Cancel
        </button>
        <button
          type="submit"
          disabled={create.isPending}
          aria-busy={create.isPending || undefined}
          className={`${compactButtonClass.primary} max-sm:min-h-11`}
        >
          <Saving pending={create.isPending} />
          Add heap
        </button>
      </div>
    </form>
  );
}

/**
 * The team's own tags, used in every heap of the team. You make and edit them, as `allowed_actions` says; they
 * can't be deleted. Loading and failing show in the section, and the rest of the page as usual.
 */
function TagsSection({ team }: { team: Team }) {
  const tags = useTeamTags(team.slug);
  const name = useTeamName(team);
  const settings: TagSettings = { scope: { kind: "team", team: team.slug }, teamName: name };

  let body;
  if (!tags.data) {
    body = tags.isError ? (
      <>
        <p role="alert" className="text-sm text-overdue-ink">
          {tags.error.message}
        </p>
        <RequestId error={tags.error} />
      </>
    ) : (
      <p className="text-sm text-muted">Loading tags…</p>
    );
  } else {
    body = (
      <>
        {tags.data.allowed_actions.includes("create") && <NewTagForm settings={settings} />}
        {tags.data.tags.length === 0 ? (
          <p className="text-sm break-words text-muted">
            No team tags yet. A team tag can be used in every heap of {name}.
          </p>
        ) : (
          <div className={tagCardClass}>
            <ul className="divide-y divide-line">
              {tags.data.tags.map((tag) => (
                <TagRow key={tag.id} tag={tag} settings={settings} />
              ))}
            </ul>
          </div>
        )}
      </>
    );
  }
  return (
    <section aria-labelledby="team-tags" className="flex flex-col gap-2 max-sm:gap-2.5">
      <h2 id="team-tags" className={sectionTitleClass}>
        Tags
      </h2>
      <p className="text-[13px] break-words text-muted max-sm:text-sm">Used in every heap of {name}.</p>
      {body}
    </section>
  );
}

type HeapAction = "rename" | "slug" | "archive" | "history";

/**
 * A heap: its name, "14 open", Open, and its actions under ⋯ (a sheet on a phone, where the whole row opens the heap).
 * Rename and Link name edit the row in place.
 */
function HeapRow({ team, heap, phone }: { team: string; heap: Heap; phone: boolean }) {
  const update = useUpdateHeap(team);
  const { archive, unarchive, mutation: setArchived, confirm } = useArchiveHeap(team);
  const [editing, setEditing] = useState<TeamEdit | null>(null);
  const [history, setHistory] = useState(false);
  // After Save, Cancel or Escape, focus goes back to the ⋯ the editor came from.
  const { ref: moreButton, returnFocus } = useReturnFocus<HTMLButtonElement>(editing !== null);
  const archived = heap.archived_at !== null;
  const can = (action: Heap["allowed_actions"][number]) => heap.allowed_actions.includes(action);
  const close = () => {
    returnFocus();
    setEditing(null);
    update.reset();
  };

  const actions: { id: HeapAction; label: string }[] = [
    ...(can("rename") ? [{ id: "rename", label: "Rename" } as const, { id: "slug", label: "Link name" } as const] : []),
    ...(can(archived ? "unarchive" : "archive")
      ? [{ id: "archive", label: archived ? "Unarchive" : "Archive" } as const]
      : []),
    ...(can("view_history") ? [{ id: "history", label: history ? "Hide history" : "History" } as const] : []),
  ];
  const act = (id: HeapAction) => {
    if (id === "rename") setEditing("name");
    if (id === "slug") setEditing("slug");
    if (id === "archive") (archived ? unarchive : archive)(heap);
    if (id === "history") setHistory((open) => !open);
  };

  const badge = archived && (
    <span className="shrink-0 rounded-md bg-sunken px-2 py-0.5 text-xs text-ink-soft">Archived</span>
  );
  const params = { team, heap: heap.slug };
  let main;
  if (editing) {
    main = (
      <div className="flex min-w-0 flex-1 items-center gap-1.5 py-1 text-sm text-muted max-sm:px-3">
        {editing === "slug" && <span aria-hidden="true">/heaps/</span>}
        <NameForm
          label={editing === "name" ? `Name of heap ${heap.name}` : `Link name of heap ${heap.name}`}
          value={editing === "name" ? heap.name : heap.slug}
          maxLength={editing === "name" ? 100 : 39}
          pending={update.isPending}
          error={update.error}
          onSave={(value) =>
            update.mutate(
              { heap, patch: editing === "name" ? { name: value } : { slug: value.trim() } },
              { onSuccess: close },
            )
          }
          onCancel={close}
          autoFocus
          classes={nameFormClasses}
        />
      </div>
    );
  } else if (phone) {
    main = (
      <Link
        to="/teams/$team/heaps/$heap"
        params={params}
        className="flex min-h-13 min-w-0 flex-1 items-center gap-3 rounded-[14px] pl-3.5 outline-none focus-visible:outline-2 focus-visible:outline-accent"
      >
        <span className="min-w-0 flex-1 font-medium break-words">{heap.name}</span>
        {badge}
        <span className="flex shrink-0 items-center text-[13px] text-muted">
          {heap.open_count} open
          <ChevronRight aria-hidden="true" className="size-4" />
        </span>
      </Link>
    );
  } else {
    main = (
      <>
        <span className="min-w-0 flex-1 font-medium break-words">{heap.name}</span>
        {badge}
        <span className="shrink-0 text-[13px] text-muted">{heap.open_count} open</span>
        <Link
          to="/teams/$team/heaps/$heap"
          params={params}
          aria-label={`Open ${heap.name}`}
          className="shrink-0 rounded-lg px-2 py-1 text-[13px] text-ink-soft hover:bg-sunken hover:text-ink pointer-coarse:min-h-11 pointer-coarse:content-center"
        >
          Open
        </Link>
      </>
    );
  }

  return (
    <li className="flex flex-col">
      <div className="flex items-center gap-3 px-2 py-2.5 max-sm:gap-1 max-sm:p-0 max-sm:pr-1">
        {main}
        {actions.length > 0 && !editing && (
          <HeapActions heap={heap} actions={actions} buttonRef={moreButton} onAction={act} />
        )}
      </div>
      <ProblemText error={setArchived.error} className="px-2 pb-2 text-overdue-ink max-sm:px-3.5" />
      {confirm}
      {history && (
        <div className="px-2 pb-2 max-sm:px-3.5">
          <AuditHistory scope={{ team }} entityId={heap.id} />
        </div>
      )}
    </li>
  );
}

/**
 * The heap's ⋯: a menu, which on a phone is a sheet from the bottom (`MenuPopover`), as the team's ⋯ is. A touch opens
 * it on release, so lifting the finger never picks an entry.
 */
function HeapActions({
  heap,
  actions,
  buttonRef,
  onAction,
}: {
  heap: Heap;
  actions: { id: HeapAction; label: string }[];
  buttonRef: Ref<HTMLButtonElement>;
  onAction: (id: HeapAction) => void;
}) {
  const label = `Actions for ${heap.name}`;
  return (
    <MenuTrigger>
      <Button ref={buttonRef} aria-label={label} className={moreButtonClass}>
        <Ellipsis aria-hidden="true" className="size-4" />
      </Button>
      <MenuPopover placement="bottom end">
        <Menu aria-label={label} className="outline-none" onAction={(key) => onAction(key as HeapAction)}>
          {actions.map(({ id, label }) => (
            <MenuEntry key={id} id={id}>
              {label}
            </MenuEntry>
          ))}
        </Menu>
      </MenuPopover>
    </MenuTrigger>
  );
}
