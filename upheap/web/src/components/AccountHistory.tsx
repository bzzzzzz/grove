// The account's History card: the user's own heap priority, default heap and item opening changes. The server words
// each line; this only lays them out (ux.md, History).
import type { AccountEvent } from "../api/schema";
import { useAccountHistory } from "../api/queries/audit";
import { AccountCard } from "./AccountCard";
import { Disclosure, PagedHistory } from "./AuditHistory";

/** The History card, with a collapsed disclosure that loads the account's history only once it is opened. */
export function HistoryCard() {
  return (
    <AccountCard id="history" title="History">
      <Disclosure label="Changes to your account" className="mt-3">
        <AccountHistory />
      </Disclosure>
    </AccountCard>
  );
}

/** The entries of the account's history, a page at a time. */
function AccountHistory() {
  return (
    <PagedHistory
      history={useAccountHistory()}
      empty="No account changes yet."
      row={(event) => <AccountEventRow key={event.id} event={event} />}
    />
  );
}

function AccountEventRow({ event }: { event: AccountEvent }) {
  return (
    <li className="py-2 text-sm wrap-anywhere">
      <p>
        {event.description}
        <time dateTime={new Date(event.created_at).toISOString()} className="ml-2 text-xs text-muted">
          {event.created_label}
        </time>
      </p>
    </li>
  );
}
