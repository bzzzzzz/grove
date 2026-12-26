// Asking a local server's API, which answers in JSON, and an error as `{code, message}`.
import { fetchSignedIn } from "./shell";

/** An answer of the API that isn't a success: its status, and the `{code, message}` it sent. */
export class ApiError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
  ) {
    super(message);
  }
}

/** What to say of `error`: the server's own words, or `otherwise` when it isn't one of the API's. */
export const messageOf = (error: unknown, otherwise = "Something went wrong.") =>
  error instanceof ApiError ? error.message : otherwise;

/**
 * Whether a query that failed asks again. What the server refused it refuses again; only one that can't be reached
 * might come back.
 */
export const retryUnreachable = (failures: number, error: Error) =>
  (!(error instanceof ApiError) || error.status === 0) && failures < 2;

/** Loads the page again when the session has ended: the server then says how to get back in, and Grove.app does it. */
export function leaveIfSignedOut(error: unknown) {
  // In development the app comes from Vite, which has no session, so it would load for ever.
  if (import.meta.env.PROD && error instanceof ApiError && error.status === 401) window.location.reload();
}

/** The address of a graph in the API. */
export const graphBase = (graph: string) => `/api/graphs/${encodeURIComponent(graph)}`;

/** A graph path in a URL: each segment encoded, the slashes kept. */
export function encodePath(path: string): string {
  return path.split("/").map(encodeURIComponent).join("/");
}

/** A request that writes `body`. */
export const sending = (method: "POST" | "PUT", body: object): RequestInit => ({
  method,
  headers: { "Content-Type": "application/json", "X-CSRF-Protection": "1" },
  body: JSON.stringify(body),
});

/** What the API answers; an `ApiError` when it refuses, or with the status 0 and `unreachable` when nothing answers. */
export async function askJson<T>(url: string, unreachable: string, init?: RequestInit): Promise<T> {
  let response: Response;
  try {
    response = await fetchSignedIn(url, { ...init, headers: { Accept: "application/json", ...init?.headers } });
  } catch {
    throw new ApiError(0, "offline", unreachable);
  }
  const text = await response.text();
  let body: unknown = null;
  try {
    body = text === "" ? null : JSON.parse(text);
  } catch {
    // Not the API's own answer.
  }
  if (response.ok) return body as T;
  const said = body as { code?: string; message?: string } | null;
  throw new ApiError(
    response.status,
    said?.code ?? "failed",
    said?.message ?? `The server answered ${response.status}.`,
  );
}
