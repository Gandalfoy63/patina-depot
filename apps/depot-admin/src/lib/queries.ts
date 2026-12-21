import { useQueryClient } from "@tanstack/react-query";
import { useI18n } from "../i18n/I18n";
import { ApiError } from "./api";

export const keys = {
  session: ["session"] as const,
  dashboard: ["dashboard"] as const,
  library: ["library"] as const,
  games: ["games"] as const,
  systemFiles: ["system-files"] as const,
  executables: (gameId: string) => ["executables", gameId] as const,
  users: ["users"] as const,
  settings: ["settings"] as const,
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
};

/** The message to show for a failed request, in the UI language. */
export function useErrorMessage() {
  const { t, locale } = useI18n();
  const client = useQueryClient();
  return (error: unknown): string => {
    if (!(error instanceof ApiError)) return t("error-internal");
    // The session ended in another tab or timed out: back to the sign-in form.
    if (error.code === "unauthorized") void client.invalidateQueries({ queryKey: keys.session });
    // The Depot writes its own explanations in English.
    const hasDetail = error.code === "invalid_input" || error.code === "conflict";
    if (hasDetail && locale === "en") return error.message;
    if (error.code === "rate_limited" && error.retryAfterSeconds) {
      return t("error-rate_limited-wait", { seconds: error.retryAfterSeconds });
    }
    return t(`error-${error.code}`);
  };
}
