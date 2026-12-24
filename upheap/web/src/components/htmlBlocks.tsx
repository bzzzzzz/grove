import { apiUrl } from "../api/address";
import { BASE } from "../basePath";

type HeapRef = { team: string; heap: string };

/** The address the API serves a version's HTML block from, to frames only. */
export function htmlBlockAddress(heap: HeapRef, item: string, document: number, version: number, key: string): string {
  return apiUrl(
    `/api/v1/teams/${heap.team}/heaps/${heap.heap}/items/${item}/documents/${document}/versions/${version}/blocks/${key}`,
  );
}

/** The web app's page that shows a version's HTML block alone, full width. */
export function htmlBlockPage(heap: HeapRef, item: string, document: number, version: number, key: string): string {
  return `${BASE}/teams/${heap.team}/heaps/${heap.heap}/items/${item}/d${document}/versions/${version}/blocks/${key}`;
}

/** Who published a version, as the document's header and the line above its HTML blocks name them. */
export function publisherName({
  created_by,
  run_id,
}: {
  created_by?: { display_name: string } | null;
  run_id?: string | null;
}): string {
  const name = created_by?.display_name ?? "Someone";
  return run_id ? `${name}'s agent` : name;
}

/** The line above every HTML block, outside its frame: who made it, and that Upheap never asks for a password in it. */
export function FramePublisher({ by }: { by?: string }) {
  return <span>{by !== undefined && `HTML by ${by}, not Upheap. `}Upheap never asks for your password here.</span>;
}
