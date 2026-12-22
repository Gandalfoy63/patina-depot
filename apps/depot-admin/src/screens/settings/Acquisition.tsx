import { Badge, Button, ErrorState, Skeleton } from "@patina/ui";
import { useQuery } from "@tanstack/react-query";
import { CircleCheck, CircleHelp, CircleX } from "lucide-react";
import { useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { keys, useErrorMessage } from "../../lib/queries";
import { Panel } from "../Dashboard";

function Reachability({ isReachable }: { isReachable: boolean | null }) {
  const { t } = useI18n();
  if (isReachable === null) {
    return <Badge icon={CircleHelp}>{t("acquisition-unknown")}</Badge>;
  }
  return isReachable ? (
    <Badge tone="success" icon={CircleCheck}>
      {t("acquisition-reachable")}
    </Badge>
  ) : (
    <Badge tone="danger" icon={CircleX}>
      {t("acquisition-unreachable")}
    </Badge>
  );
}

/** What the running Depot searches and downloads with. */
export function AcquisitionPanel() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const status = useQuery({ queryKey: keys.acquisition, queryFn: api.acquisition });
  return (
    <Panel title={t("acquisition-title")}>
      {status.isPending && <Skeleton className="h-24" />}
      {status.isError && (
        <ErrorState
          title={t("acquisition-error")}
          message={errorMessage(status.error)}
          action={<Button onClick={() => void status.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {status.data && !status.data.is_enabled && (
        <p className="fade-in text-fg-muted">{t("acquisition-off")}</p>
      )}
      {status.data?.is_enabled && (
        <>
          <p className="fade-in text-fg-muted">{t("acquisition-description")}</p>
          <ul className="fade-in flex flex-col divide-y divide-border rounded-md border border-border">
            {status.data.sources.map((source) => (
              <li
                key={`${source.kind}-${source.name}`}
                className="flex items-center gap-4 px-4 py-2"
              >
                <span className="flex-1 truncate">
                  {t(
                    source.uses_flaresolverr
                      ? "acquisition-source-flaresolverr"
                      : "acquisition-source",
                    { kind: t(`acquisition-kind-${source.kind}`), name: source.name },
                  )}
                </span>
                <Reachability isReachable={source.is_reachable} />
              </li>
            ))}
            <li className="flex items-center gap-4 px-4 py-2">
              <span className="flex-1 truncate">
                {status.data.download_client_version
                  ? t("acquisition-download-client-version", {
                      version: status.data.download_client_version,
                    })
                  : t("acquisition-download-client")}
              </span>
              <Reachability isReachable={status.data.is_download_client_reachable} />
            </li>
          </ul>
        </>
      )}
    </Panel>
  );
}
