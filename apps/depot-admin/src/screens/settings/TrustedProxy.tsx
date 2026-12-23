import type { SettingField } from "@patina/bindings/SettingField";
import { Button } from "@patina/ui";
import { useQuery } from "@tanstack/react-query";
import { CircleCheck, Network, TriangleAlert } from "lucide-react";
import { useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { keys } from "../../lib/queries";
import { useDrafts } from "./drafts";

export const TRUSTED_PROXY = "trusted_proxy";
/** The owner opens the proxy's address in another tab and looks here again. */
const REFRESH_MS = 4_000;
const UNDO_MINUTES = 10;

export function useSeenProxies(isEnabled = true) {
  return useQuery({
    queryKey: keys.proxies,
    queryFn: api.proxies,
    refetchInterval: REFRESH_MS,
    enabled: isEnabled,
  });
}

/** Offers the addresses proxies really use, and warns about any other. */
export function ProxyHelp({ field }: { field: SettingField }) {
  const { t } = useI18n();
  const { drafts, problems, setDraft } = useDrafts();
  const { data } = useSeenProxies();
  if (!data || problems[field.name]) return null;
  const draft = drafts[field.name];
  const value = (draft === undefined ? field.value : draft)?.trim() ?? "";
  const isWaiting = draft !== undefined || field.needs_restart;
  const isSeen = data.seen.some(({ address }) => address === value);
  const others = data.seen.filter(({ address }) => address !== value);

  if (value !== "" && isSeen) {
    return (
      <p className="flex items-start gap-2 text-fg-muted">
        <CircleCheck size={16} className="mt-0.5 shrink-0 text-success" aria-hidden />
        {t("proxy-seen")}
      </p>
    );
  }
  // It works without having been seen since the start: nothing to warn about.
  if (value !== "" && !isWaiting) return null;
  return (
    <div role="status" className="flex flex-col items-start gap-2">
      {value !== "" ? (
        <p className="flex items-start gap-2 text-warning">
          <TriangleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
          {t("proxy-not-seen", { address: value, minutes: UNDO_MINUTES })}
        </p>
      ) : (
        <p className="flex items-start gap-2 text-fg-muted">
          <Network size={16} className="mt-0.5 shrink-0" aria-hidden />
          {t(others.length > 0 ? "proxy-found" : "proxy-find")}
        </p>
      )}
      {others.map(({ address }) => (
        <Button key={address} size="sm" onClick={() => setDraft(field.name, address)}>
          {t("action-use-address", { address })}
        </Button>
      ))}
    </div>
  );
}

/** Before the restart that applies a proxy: what could shut the owner out. */
export function ProxyWarning({ field }: { field: SettingField }) {
  const { t } = useI18n();
  const { data } = useSeenProxies();
  if (!data || !field.value) return null;
  const isSeen = data.seen.some(({ address }) => address === field.value);
  return (
    <div className="flex items-start gap-2 rounded-md border border-warning p-3">
      <TriangleAlert size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
      <div className="flex min-w-0 flex-col gap-2">
        {!isSeen && <p>{t("proxy-not-seen", { address: field.value, minutes: UNDO_MINUTES })}</p>}
        {!data.this_page && <p>{t("proxy-page-stops", { address: window.location.origin })}</p>}
        {isSeen && data.this_page && <p>{t("proxy-only")}</p>}
      </div>
    </div>
  );
}
