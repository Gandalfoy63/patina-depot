import type { AcquisitionStatus } from "@patina/bindings/AcquisitionStatus";
import type { AddDisk } from "@patina/bindings/AddDisk";
import type { AddMagnet } from "@patina/bindings/AddMagnet";
import type { AdminGame } from "@patina/bindings/AdminGame";
import type { AdminGameMetadata } from "@patina/bindings/AdminGameMetadata";
import type { AdminRequest } from "@patina/bindings/AdminRequest";
import type { AdminSession } from "@patina/bindings/AdminSession";
import type { AdminSystemFile } from "@patina/bindings/AdminSystemFile";
import type { ApiErrorBody } from "@patina/bindings/ApiErrorBody";
import type { ApiErrorCode } from "@patina/bindings/ApiErrorCode";
import type { ApproveDiscordRequest } from "@patina/bindings/ApproveDiscordRequest";
import type { ChatReport } from "@patina/bindings/ChatReport";
import type { CreatedKey } from "@patina/bindings/CreatedKey";
import type { Dashboard } from "@patina/bindings/Dashboard";
import type { DepotChallenge } from "@patina/bindings/DepotChallenge";
import type { DepotRun } from "@patina/bindings/DepotRun";
import type { DepotSettings } from "@patina/bindings/DepotSettings";
import type { DepotTool } from "@patina/bindings/DepotTool";
import type { DepotUser } from "@patina/bindings/DepotUser";
import type { DiagnosticsReport } from "@patina/bindings/DiagnosticsReport";
import type { DiagnosticsText } from "@patina/bindings/DiagnosticsText";
import type { DiscordAdmin } from "@patina/bindings/DiscordAdmin";
import type { DiscordBotSettings } from "@patina/bindings/DiscordBotSettings";
import type { DiscordBotStatus } from "@patina/bindings/DiscordBotStatus";
import type { DiskAnswer } from "@patina/bindings/DiskAnswer";
import type { DiskAnswers } from "@patina/bindings/DiskAnswers";
import type { DiskAnswersResult } from "@patina/bindings/DiskAnswersResult";
import type { DiskChanges } from "@patina/bindings/DiskChanges";
import type { DiskImport } from "@patina/bindings/DiskImport";
import type { DiskItemAnswer } from "@patina/bindings/DiskItemAnswer";
import type { DiskItems } from "@patina/bindings/DiskItems";
import type { DiskMoves } from "@patina/bindings/DiskMoves";
import type { ExecutableCandidate } from "@patina/bindings/ExecutableCandidate";
import type { FolderListing } from "@patina/bindings/FolderListing";
import type { GameContents } from "@patina/bindings/GameContents";
import type { ImportDisks } from "@patina/bindings/ImportDisks";
import type { ImportInbox } from "@patina/bindings/ImportInbox";
import type { ImportOrigin } from "@patina/bindings/ImportOrigin";
import type { ImportRequest } from "@patina/bindings/ImportRequest";
import type { KeyQuota } from "@patina/bindings/KeyQuota";
import type { LibraryStatus } from "@patina/bindings/LibraryStatus";
import type { LogLevel } from "@patina/bindings/LogLevel";
import type { LogLine } from "@patina/bindings/LogLine";
import type { MetadataMatch } from "@patina/bindings/MetadataMatch";
import type { MetadataScan } from "@patina/bindings/MetadataScan";
import type { MetadataStatus } from "@patina/bindings/MetadataStatus";
import type { NewChallenge } from "@patina/bindings/NewChallenge";
import type { OwnerStatus } from "@patina/bindings/OwnerStatus";
import type { PresenceGame } from "@patina/bindings/PresenceGame";
import type { ProxiesView } from "@patina/bindings/ProxiesView";
import type { ReleaseCandidate } from "@patina/bindings/ReleaseCandidate";
import type { RestartRequest } from "@patina/bindings/RestartRequest";
import type { ServiceTestResult } from "@patina/bindings/ServiceTestResult";
import type { SettingChange } from "@patina/bindings/SettingChange";
import type { SettingProblem } from "@patina/bindings/SettingProblem";
import type { SettingService } from "@patina/bindings/SettingService";
import type { SettingsErrorBody } from "@patina/bindings/SettingsErrorBody";
import type { SettingsView } from "@patina/bindings/SettingsView";
import type { SetupChecklist } from "@patina/bindings/SetupChecklist";
import type { SetupReport } from "@patina/bindings/SetupReport";
import type { StorageReport } from "@patina/bindings/StorageReport";
import type { TestServiceRequest } from "@patina/bindings/TestServiceRequest";
import type { UpdateGameMetadata } from "@patina/bindings/UpdateGameMetadata";
import type { UpdateGameRequest } from "@patina/bindings/UpdateGameRequest";
import type { UpdateKeyRequest } from "@patina/bindings/UpdateKeyRequest";
import type { UpdateSettingsRequest } from "@patina/bindings/UpdateSettingsRequest";
import type { UpdateSettingValues } from "@patina/bindings/UpdateSettingValues";
import type { UpdateSetup } from "@patina/bindings/UpdateSetup";
import type { UpdateUserRequest } from "@patina/bindings/UpdateUserRequest";
import { resolveLocale } from "@patina/ui";

const BASE = "/api/v1/admin";
const REQUEST_TIMEOUT_MS = 15_000;
/** Service tests and diagnostics ask outside services, which have their own shorter limits. */
const CHECK_TIMEOUT_MS = 60_000;
/** A share that is asleep takes a while to wake up. */
const SHARE_TIMEOUT_MS = 40_000;
/** Many files on a slow share. The Depot goes on with it if the page stops waiting. */
const DELETE_TIMEOUT_MS = 10 * 60_000;
/** While the Depot restarts, a question it cannot answer must end soon. */
const POLL_TIMEOUT_MS = 3_000;
const CSRF_HEADER = "X-CSRF-Token";
/** An upload that sends nothing for this long has stalled. */
const UPLOAD_STALL_MS = 60_000;

/** A failed request, with the Depot's error code when it sent one. */
export class ApiError extends Error {
  readonly code: ApiErrorCode | "network";
  readonly retryAfterSeconds: number | null;
  /** What is wrong with each setting of a refused change. */
  readonly problems: SettingProblem[];
  /** The message is in the page's language. Others are in English. */
  readonly isWorded: boolean;

  constructor(
    code: ApiErrorCode | "network",
    message: string,
    retryAfterSeconds: number | null,
    problems: SettingProblem[] = [],
    isWorded = false,
  ) {
    super(message);
    this.code = code;
    this.retryAfterSeconds = retryAfterSeconds;
    this.problems = problems;
    this.isWorded = isWorded;
  }
}

function isErrorBody(value: unknown): value is ApiErrorBody | SettingsErrorBody {
  return typeof value === "object" && value !== null && "code" in value && "message" in value;
}

function toError(
  status: number,
  payload: unknown,
  retryAfterHeader: string | null,
  isWorded = false,
): ApiError {
  const retryAfter = Number(retryAfterHeader);
  return isErrorBody(payload)
    ? new ApiError(
        payload.code,
        payload.message,
        Number.isFinite(retryAfter) ? retryAfter : null,
        "problems" in payload ? payload.problems : [],
        isWorded,
      )
    : new ApiError("internal", `The Depot answered ${status}.`, null);
}

function parseError(status: number, text: string, retryAfterHeader: string | null): ApiError {
  let payload: unknown = null;
  try {
    payload = JSON.parse(text);
  } catch {
    payload = null;
  }
  return toError(status, payload, retryAfterHeader);
}

export type Upload = { done: Promise<void>; cancel: () => void };

/**
 * Sends a file to the import inbox. Fetch cannot report upload progress, so
 * this uses XMLHttpRequest, aborted when no bytes move for a minute.
 */
export function uploadFile(file: File, onProgress: (sentBytes: number) => void): Upload {
  const xhr = new XMLHttpRequest();
  let stallTimer: number | undefined;
  const done = new Promise<void>((resolve, reject) => {
    const watchStall = () => {
      window.clearTimeout(stallTimer);
      stallTimer = window.setTimeout(() => xhr.abort(), UPLOAD_STALL_MS);
    };
    xhr.open("PUT", `${BASE}/imports/files/${encodeURIComponent(file.name)}`);
    xhr.withCredentials = true;
    xhr.setRequestHeader("Content-Type", "application/octet-stream");
    if (csrfToken) xhr.setRequestHeader(CSRF_HEADER, csrfToken);
    xhr.upload.onprogress = (event) => {
      watchStall();
      onProgress(event.loaded);
    };
    xhr.onload = () => {
      window.clearTimeout(stallTimer);
      if (xhr.status >= 200 && xhr.status < 300) resolve();
      else reject(parseError(xhr.status, xhr.responseText, xhr.getResponseHeader("Retry-After")));
    };
    xhr.onerror = () => {
      window.clearTimeout(stallTimer);
      reject(new ApiError("network", "The Depot did not answer.", null));
    };
    xhr.onabort = () => {
      window.clearTimeout(stallTimer);
      reject(new ApiError("network", "The upload stopped.", null));
    };
    watchStall();
    xhr.send(file);
  });
  return { done, cancel: () => xhr.abort() };
}

/** The CSRF token of the current session, sent with every change. */
let csrfToken: string | null = null;
export function setCsrfToken(token: string | null) {
  csrfToken = token;
}

async function request<T>(
  method: string,
  path: string,
  body?: unknown,
  timeoutMs = REQUEST_TIMEOUT_MS,
): Promise<T> {
  // Settings, checks and test results come worded in the page's language.
  const headers: Record<string, string> = { "Accept-Language": resolveLocale("system") };
  if (body !== undefined) headers["Content-Type"] = "application/json";
  if (method !== "GET" && csrfToken) headers[CSRF_HEADER] = csrfToken;
  let response: Response;
  try {
    response = await fetch(`${BASE}${path}`, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      credentials: "same-origin",
      signal: AbortSignal.timeout(timeoutMs),
    });
  } catch {
    throw new ApiError("network", "The Depot did not answer.", null);
  }
  if (response.status === 204 || response.status === 202) return undefined as T;
  const payload: unknown = await response.json().catch(() => null);
  if (!response.ok) {
    const { headers } = response;
    // The Depot names the language of the messages it words for the page.
    throw toError(
      response.status,
      payload,
      headers.get("Retry-After"),
      headers.has("Content-Language"),
    );
  }
  return payload as T;
}

/** A picture the Depot found for a game. */
export function gameArtUrl(game: AdminGame, kind: "cover" | "hero" | "logo"): string {
  return `${BASE}/games/${encodeURIComponent(game.id)}/art/${kind}?v=${game.art.changed_at}`;
}

function diskPath(name: string): string {
  return `/disks/${encodeURIComponent(name)}`;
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
  gameContents: (gameId: string) =>
    request<GameContents>("GET", `/games/${encodeURIComponent(gameId)}/contents`),
  systemFiles: () => request<AdminSystemFile[]>("GET", "/system-files"),
  tools: () => request<DepotTool[]>("GET", "/tools"),
  /** `build` for one previous build, `game` for the game with all its builds. */
  deleteGame: (gameId: string, scope: "build" | "game") =>
    request<void>(
      "DELETE",
      `/games/${encodeURIComponent(gameId)}?scope=${scope}`,
      undefined,
      DELETE_TIMEOUT_MS,
    ),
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
      receives_alerts: null,
      mute_chat_hours: null,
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
  setKeyChat: (keyId: number, canChat: boolean) =>
    request<void>("PATCH", `/keys/${keyId}`, { can_chat: canChat } satisfies UpdateKeyRequest),
  challenges: () => request<DepotChallenge[]>("GET", "/challenges"),
  challengeGames: () => request<PresenceGame[]>("GET", "/challenges/games"),
  createChallenge: (challenge: NewChallenge) => request<void>("POST", "/challenges", challenge),
  deleteChallenge: (challengeId: number) => request<void>("DELETE", `/challenges/${challengeId}`),
  chatReports: () => request<ChatReport[]>("GET", "/chat/reports"),
  dismissChatReport: (reportId: number) => request<void>("DELETE", `/chat/reports/${reportId}`),
  removeChatMessage: (messageId: number) => request<void>("DELETE", `/chat/messages/${messageId}`),
  discord: () => request<DiscordAdmin>("GET", "/discord"),
  discordBot: () => request<DiscordBotStatus>("GET", "/discord/bot"),
  updateDiscordBot: (settings: DiscordBotSettings) =>
    request<void>("PUT", "/discord/bot", settings),
  approveDiscord: (requestId: number, approval: ApproveDiscordRequest) =>
    request<void>("POST", `/discord/requests/${requestId}/approve`, approval),
  declineDiscord: (requestId: number) => request<void>("DELETE", `/discord/requests/${requestId}`),
  unlinkDiscord: (userId: number) => request<void>("DELETE", `/users/${userId}/discord`),
  setKeyQuota: (keyId: number, quota: KeyQuota | null) =>
    request<void>("PUT", `/keys/${keyId}/quota`, { quota }),
  storage: () => request<StorageReport>("GET", "/storage"),
  settings: () => request<DepotSettings>("GET", "/settings"),
  updateSettings: (settings: UpdateSettingsRequest) =>
    request<DepotSettings>("PUT", "/settings", settings),
  owner: () => request<OwnerStatus>("GET", "/owner"),
  settingValues: () => request<SettingsView>("GET", "/settings/values"),
  updateSettingValues: (changes: SettingChange[]) =>
    request<SettingsView>("PUT", "/settings/values", { changes } satisfies UpdateSettingValues),
  proxies: () => request<ProxiesView>("GET", "/settings/proxies"),
  testService: (service: SettingService, values: SettingChange[]) =>
    request<ServiceTestResult>(
      "POST",
      `/settings/services/${service}/test`,
      { values } satisfies TestServiceRequest,
      CHECK_TIMEOUT_MS,
    ),
  run: () => request<DepotRun>("GET", "/run"),
  pollRun: () => request<DepotRun>("GET", "/run", undefined, POLL_TIMEOUT_MS),
  restart: (evenIfBusy: boolean) =>
    request<void>("POST", "/restart", { even_if_busy: evenIfBusy } satisfies RestartRequest),
  diagnostics: () => request<DiagnosticsReport>("GET", "/diagnostics", undefined, CHECK_TIMEOUT_MS),
  runDiagnostics: () =>
    request<DiagnosticsReport>("POST", "/diagnostics", undefined, CHECK_TIMEOUT_MS),
  diagnosticsText: () =>
    request<DiagnosticsText>("GET", "/diagnostics/report", undefined, CHECK_TIMEOUT_MS),
  recentLog: (level: LogLevel | null, search: string) => {
    const query = new URLSearchParams();
    if (level) query.set("level", level);
    if (search) query.set("search", search);
    return request<LogLine[]>("GET", `/diagnostics/log?${query}`);
  },
  setup: () => request<SetupChecklist>("GET", "/setup"),
  hideSetup: (isHidden: boolean) =>
    request<SetupChecklist>("PUT", "/setup", { is_hidden: isHidden } satisfies UpdateSetup),
  setupReports: () => request<SetupReport[]>("GET", "/setup-reports"),
  requests: () => request<AdminRequest[]>("GET", "/requests"),
  addMagnet: (magnet: AddMagnet) => request<void>("POST", "/requests/magnet", magnet),
  approveRequest: (requestId: number) => request<void>("POST", `/requests/${requestId}/approve`),
  declineRequest: (requestId: number, reason: string | null) =>
    request<void>("POST", `/requests/${requestId}/decline`, { reason }),
  fulfilRequest: (requestId: number, gameId: string | null) =>
    request<void>("POST", `/requests/${requestId}/fulfil`, { game_id: gameId }),
  acquisition: () => request<AcquisitionStatus>("GET", "/acquisition"),
  requestReleases: (requestId: number) =>
    request<ReleaseCandidate[]>("GET", `/requests/${requestId}/releases`),
  searchRequest: (requestId: number) => request<void>("POST", `/requests/${requestId}/search`),
  grabRelease: (requestId: number, releaseId: number) =>
    request<void>("POST", `/requests/${requestId}/grab`, { release_id: releaseId }),
  acceptSetupReport: (reportId: number) => request<void>("POST", `/setup-reports/${reportId}`),
  dismissSetupReport: (reportId: number) => request<void>("DELETE", `/setup-reports/${reportId}`),
  imports: () => request<ImportInbox>("GET", "/imports"),
  startImport: (origin: ImportOrigin, name: string, choice: ImportRequest) =>
    request<void>(
      "POST",
      `/imports/${origin === "finished" ? "finished" : "files"}/${encodeURIComponent(name)}/import`,
      choice,
    ),
  deleteImport: (name: string) =>
    request<void>("DELETE", `/imports/files/${encodeURIComponent(name)}`),
  disks: () => request<ImportDisks>("GET", "/disks"),
  /** Relative to the shares tree; empty for its top. */
  folders: (path: string) =>
    request<FolderListing>(
      "GET",
      `/folders?${new URLSearchParams({ path })}`,
      undefined,
      SHARE_TIMEOUT_MS,
    ),
  addDisk: (path: string, name: string | null) =>
    request<void>("POST", "/disks", { path, name } satisfies AddDisk, SHARE_TIMEOUT_MS),
  /** Forgets the disk. No file is touched. */
  removeDisk: (name: string) => request<void>("DELETE", diskPath(name)),
  updateDisk: (name: string, changes: Partial<DiskChanges>) =>
    request<void>("PATCH", diskPath(name), {
      mode: null,
      is_automatic: null,
      skipped_folders: null,
      ...changes,
    } satisfies DiskChanges),
  scanDisk: (name: string) => request<void>("POST", `${diskPath(name)}/scan`),
  stopDisk: (name: string) => request<void>("POST", `${diskPath(name)}/stop`),
  diskItems: (name: string, status: string, search: string, cursor: number | null) => {
    const query = new URLSearchParams();
    if (status) query.set("status", status);
    if (search) query.set("search", search);
    if (cursor !== null) query.set("cursor", String(cursor));
    return request<DiskItems>("GET", `${diskPath(name)}/items?${query}`);
  },
  answerDiskItem: (name: string, itemId: number, answer: DiskAnswer) =>
    request<void>("PATCH", `${diskPath(name)}/items/${itemId}`, answer),
  /** Up to 500 at once. A refused one does not stop the others. */
  answerDiskItems: (name: string, answers: DiskItemAnswer[]) =>
    request<DiskAnswersResult>(
      "POST",
      `${diskPath(name)}/answers`,
      { answers } satisfies DiskAnswers,
      SHARE_TIMEOUT_MS,
    ),
  /** Every disk's when `disk` is empty, the latest first. */
  diskHistory: (disk: string, search: string, cursor: number | null) => {
    const query = new URLSearchParams();
    if (disk) query.set("disk", disk);
    if (search) query.set("search", search);
    if (cursor !== null) query.set("cursor", String(cursor));
    return request<DiskMoves>("GET", `/disk-history?${query}`);
  },
  undoDiskMove: (moveId: number) => request<void>("POST", `/disk-history/${moveId}/undo`),
  /** No ids: everything that is ready. */
  importDisk: (name: string, ids: number[]) =>
    request<void>("POST", `${diskPath(name)}/import`, { ids } satisfies DiskImport),
  metadata: () => request<MetadataStatus>("GET", "/metadata"),
  /** Only what is missing, or every game again. */
  scanMetadata: (isWhole: boolean) =>
    request<void>("POST", "/metadata/scan", { is_whole: isWhole } satisfies MetadataScan),
  gameMetadata: (gameId: string) =>
    request<AdminGameMetadata>("GET", `/games/${encodeURIComponent(gameId)}/metadata`),
  /** Games with a name like `title`, asked of the services now. */
  findMetadata: async (gameId: string, title: string): Promise<MetadataMatch[]> => {
    const query = new URLSearchParams({ search: title });
    const answer = await request<AdminGameMetadata>(
      "GET",
      `/games/${encodeURIComponent(gameId)}/metadata?${query}`,
      undefined,
      CHECK_TIMEOUT_MS,
    );
    return answer.matches;
  },
  updateGameMetadata: (gameId: string, change: Partial<UpdateGameMetadata>) =>
    request<AdminGameMetadata>(
      "PUT",
      `/games/${encodeURIComponent(gameId)}/metadata`,
      { choice: null, own: null, ...change } satisfies UpdateGameMetadata,
      CHECK_TIMEOUT_MS,
    ),
};
