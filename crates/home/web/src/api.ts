import { askJson } from "@grove/web-shared/http";

export interface Page {
  name: string;
  title: string;
}

const UNREACHABLE = "Grove can't be reached.";

export const readPages = () => askJson<Page[]>("/api/pages", UNREACHABLE);

/** An address that opens the page at `path`, signed in. It may work only once. */
export async function askAddress(name: string, path: string): Promise<string> {
  const url = `/api/pages/${encodeURIComponent(name)}/address?path=${encodeURIComponent(path)}`;
  return (await askJson<{ address: string }>(url, UNREACHABLE)).address;
}
