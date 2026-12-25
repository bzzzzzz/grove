// Grove's address: `/browse/g/Life` is `/g/Life` of the page of `browse`. The names are of the extensions.

export interface Place {
  name: string;
  /** The page's own path, with its query and fragment. Without it, wherever the page was. */
  path?: string;
}

/** What an address names; undefined for `/`. */
export function readAddress(address: string): Place | undefined {
  const [, name, path] = /^\/([^/?#]+)(.*)$/s.exec(address) ?? [];
  if (name === undefined) return undefined;
  return { name: decodeURIComponent(name), path: path?.startsWith("/") ? path : undefined };
}

export function writeAddress(name: string, path: string): string {
  // `classify@studio` stays readable.
  return `/${encodeURIComponent(name).replaceAll("%40", "@")}${path}`;
}

const LAST = "grove.home.last";
const PLACES = "grove.home.places";

/** Where each page was when it was seen last, in this browser. Storage can be blocked, and then nothing is known. */
export function readPlaces(): { last?: string; places: Record<string, string> } {
  try {
    const places: unknown = JSON.parse(localStorage.getItem(PLACES) ?? "{}");
    return {
      last: localStorage.getItem(LAST) ?? undefined,
      places: typeof places === "object" && places !== null ? (places as Record<string, string>) : {},
    };
  } catch {
    return { places: {} };
  }
}

export function keepPlace(name: string, path: string) {
  try {
    localStorage.setItem(PLACES, JSON.stringify({ ...readPlaces().places, [name]: path }));
  } catch {
    // Not kept.
  }
}

export function keepLast(name: string) {
  try {
    localStorage.setItem(LAST, name);
  } catch {
    // Not kept.
  }
}
