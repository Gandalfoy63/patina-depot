import { useQueryClient } from "@tanstack/react-query";
import { useI18n } from "../i18n/I18n";
import { ApiError } from "./api";

export const keys = {
  session: ["session"] as const,
  dashboard: ["dashboard"] as const,
  library: ["library"] as const,
  games: ["games"] as const,
  systemFiles: ["system-files"] as const,
  tools: ["tools"] as const,
  executables: (gameId: string) => ["executables", gameId] as const,
  users: ["users"] as const,
  owner: ["owner"] as const,
  settings: ["settings"] as const,
  settingValues: ["settings", "values"] as const,
  proxies: ["proxies"] as const,
  run: ["run"] as const,
  diagnostics: ["diagnostics"] as const,
  log: (level: string, search: string) => ["log", level, search] as const,
  setup: ["setup"] as const,
  setupReports: ["setup-reports"] as const,
  chatReports: ["chat-reports"] as const,
  challenges: ["challenges"] as const,
  challengeGames: ["challenges", "games"] as const,
  discord: ["discord"] as const,
  discordBot: ["discord", "bot"] as const,
  storage: ["storage"] as const,
  requests: ["requests"] as const,
  acquisition: ["acquisition"] as const,
  releases: (requestId: number) => ["requests", requestId, "releases"] as const,
  imports: ["imports"] as const,
  disks: ["disks"] as const,
  diskItems: (name: string) => ["disk-items", name] as const,
  diskHistory: ["disk-history"] as const,
  folders: (path: string) => ["folders", path] as const,
  metadata: ["metadata"] as const,
  gameContents: (gameId: string) => ["games", gameId, "contents"] as const,
  gameMetadata: (gameId: string) => ["game-metadata", gameId] as const,
};

/**
 * The message to show for a failed request, in the UI language. `conflict` is
 * what a refusal means here, for the languages the Depot does not explain it in.
 */
export function useErrorMessage() {
  const { t, locale } = useI18n();
  const client = useQueryClient();
  return (error: unknown, conflict = "error-conflict"): string => {
    if (!(error instanceof ApiError)) return t("error-internal");
    // The session ended in another tab or timed out: back to the sign-in form.
    if (error.code === "unauthorized") void client.invalidateQueries({ queryKey: keys.session });
    if (error.isWorded) return error.message;
    // The Depot writes its other explanations in English.
    const hasDetail = error.code === "invalid_input" || error.code === "conflict";
    if (hasDetail && locale === "en") return error.message;
    if (error.code === "rate_limited" && error.retryAfterSeconds) {
      return t("error-rate_limited-wait", { seconds: error.retryAfterSeconds });
    }
    return t(error.code === "conflict" ? conflict : `error-${error.code}`);
  };
}

/** Changed settings show in all of these. */
export function useSettingsChanged() {
  const client = useQueryClient();
  return () => {
    for (const queryKey of [keys.run, keys.setup, keys.acquisition, keys.discord]) {
      void client.invalidateQueries({ queryKey });
    }
  };
}
