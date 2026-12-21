import type { AdminGame } from "@patina/bindings/AdminGame";
import type { AdminSession } from "@patina/bindings/AdminSession";
import type { ApiErrorBody } from "@patina/bindings/ApiErrorBody";
import type { ApiErrorCode } from "@patina/bindings/ApiErrorCode";
import type { CreatedKey } from "@patina/bindings/CreatedKey";
import type { Dashboard } from "@patina/bindings/Dashboard";
import type { DepotSettings } from "@patina/bindings/DepotSettings";
import type { DepotUser } from "@patina/bindings/DepotUser";
import type { ExecutableCandidate } from "@patina/bindings/ExecutableCandidate";
import type { LibraryStatus } from "@patina/bindings/LibraryStatus";
import type { SetupReport } from "@patina/bindings/SetupReport";
import type { UpdateGameRequest } from "@patina/bindings/UpdateGameRequest";
import type { UpdateSettingsRequest } from "@patina/bindings/UpdateSettingsRequest";
import type { UpdateUserRequest } from "@patina/bindings/UpdateUserRequest";

const BASE = "/api/v1/admin";
const REQUEST_TIMEOUT_MS = 15_000;
const CSRF_HEADER = "X-CSRF-Token";

/** A failed request, with the Depot's error code when it sent one. */
export class ApiError extends Error {
  readonly code: ApiErrorCode | "network";
  readonly retryAfterSeconds: number | null;

  constructor(code: ApiErrorCode | "network", message: string, retryAfterSeconds: number | null) {
    super(message);
    this.code = code;
    this.retryAfterSeconds = retryAfterSeconds;
  }
}

function isErrorBody(value: unknown): value is ApiErrorBody {
  return typeof value === "object" && value !== null && "code" in value && "message" in value;
}

/** The CSRF token of the current session, sent with every change. */
let csrfToken: string | null = null;
export function setCsrfToken(token: string | null) {
  csrfToken = token;
}

async function request<T>(method: string, path: string, body?: unknown): Promise<T> {
  const headers: Record<string, string> = {};
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (method !== "GET" && csrfToken) headers[CSRF_HEADER] = csrfToken;
  let response: Response;
  try {
    response = await fetch(`${BASE}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: "same-origin",
      signal: AbortSignal.timeout(REQUEST_TIMEOUT_MS),
    });
  } catch {
    throw new ApiError("network", "The Depot did not answer.", null);
  }
  if (response.status === 204 || response.status === 202) return undefined as T;
  const payload: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const retryAfter = Number(response.headers.get("Retry-After"));
    throw isErrorBody(payload)
      ? new ApiError(payload.code, payload.message, Number.isFinite(retryAfter) ? retryAfter : null)
      : new ApiError("internal", `The Depot answered ${response.status}.`, null);
  }
  return payload as T;
}

export const api = {
  session: () => request<AdminSession>("GET", "/session"),
  signIn: (username: string, password: string) =>
    request<AdminSession>("POST", "/session", { username, password }),
  signOut: () => request<void>("DELETE", "/session"),
  dashboard: () => request<Dashboard>("GET", "/dashboard"),
  library: () => request<LibraryStatus>("GET", "/library"),
  scan: () => request<void>("POST", "/library/scan"),
  games: () => request<AdminGame[]>("GET", "/games"),
  updateGame: (gameId: string, change: Partial<UpdateGameRequest>) =>
    request<AdminGame>("PATCH", `/games/${encodeURIComponent(gameId)}`, {
      title: null,
      version: null,
      executable: null,
      arguments: null,
      setup: null,
      status: null,
      ...change,
    } satisfies UpdateGameRequest),
  executables: (gameId: string) =>
    request<ExecutableCandidate[]>("GET", `/games/${encodeURIComponent(gameId)}/executables`),
  users: () => request<DepotUser[]>("GET", "/users"),
  createUser: (username: string, displayName: string) =>
    request<DepotUser>("POST", "/users", { username, display_name: displayName }),
  updateUser: (userId: number, change: Partial<UpdateUserRequest>) =>
    request<DepotUser>("PATCH", `/users/${userId}`, {
      display_name: null,
      is_disabled: null,
      ...change,
    } satisfies UpdateUserRequest),
  deleteUser: (userId: number) => request<void>("DELETE", `/users/${userId}`),
  setAccess: (userId: number, canSeeAllGames: boolean, gameIds: string[]) =>
    request<DepotUser>("PUT", `/users/${userId}/access`, {
      can_see_all_games: canSeeAllGames,
      game_ids: gameIds,
    }),
  createKey: (userId: number, label: string) =>
    request<CreatedKey>("POST", `/users/${userId}/keys`, { label }),
  revokeKey: (keyId: number) => request<void>("DELETE", `/keys/${keyId}`),
  settings: () => request<DepotSettings>("GET", "/settings"),
  updateSettings: (settings: UpdateSettingsRequest) =>
    request<DepotSettings>("PUT", "/settings", settings),
  setupReports: () => request<SetupReport[]>("GET", "/setup-reports"),
  acceptSetupReport: (reportId: number) => request<void>("POST", `/setup-reports/${reportId}`),
  dismissSetupReport: (reportId: number) => request<void>("DELETE", `/setup-reports/${reportId}`),
};
