import type { AccessMode } from "@patina/bindings/AccessMode";
import type { DepotSettings } from "@patina/bindings/DepotSettings";
import { Badge, Button, ErrorState, Field, Input, Select, Skeleton } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { CircleCheck, CircleHelp, CircleX, Info } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { keys, useErrorMessage } from "../lib/queries";
import { Panel } from "./Dashboard";

const ACCESS_MODES: AccessMode[] = ["lan", "tailscale", "public"];

export function Settings() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const settings = useQuery({ queryKey: keys.settings, queryFn: api.settings });

  return (
    <>
      <h1 className="text-2xl font-semibold">{t("nav-settings")}</h1>
      {settings.isPending && <Skeleton className="h-64" />}
      {settings.isError && (
        <ErrorState
          title={t("settings-error")}
          message={errorMessage(settings.error)}
          action={<Button onClick={() => void settings.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {settings.isSuccess && <SettingsForm current={settings.data} />}
      <AcquisitionPanel />
    </>
  );
}

function SettingsForm({ current }: { current: DepotSettings }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const [name, setName] = useState(current.name);
  const [accessMode, setAccessMode] = useState<AccessMode>(current.access_mode);
  const save = useMutation({
    mutationFn: () => api.updateSettings({ name: name.trim(), access_mode: accessMode }),
    onSuccess: (saved) => client.setQueryData(keys.settings, saved),
  });
  const isChanged = name.trim() !== current.name || accessMode !== current.access_mode;
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (isChanged && name.trim()) save.mutate();
  };

  return (
    <form onSubmit={submit} className="flex flex-col gap-6">
      <Panel title={t("settings-general")}>
        <Field label={t("field-depot-name")} description={t("field-depot-name-help")}>
          {(id) => <Input id={id} value={name} onChange={(event) => setName(event.target.value)} />}
        </Field>
      </Panel>
      <Panel title={t("settings-access")}>
        <Field label={t("field-access-mode")} description={t(`access-mode-${accessMode}-help`)}>
          {(id) => (
            <Select
              id={id}
              value={accessMode}
              onChange={(value) => setAccessMode(value as AccessMode)}
              options={ACCESS_MODES.map((mode) => ({
                value: mode,
                label: t(`access-mode-${mode}`),
              }))}
            />
          )}
        </Field>
        {current.access_mode !== current.running_access_mode && (
          <p className="reveal-in flex items-center gap-2 text-info">
            <Info size={16} aria-hidden />
            {t("access-mode-restart", { mode: t(`access-mode-${current.running_access_mode}`) })}
          </p>
        )}
      </Panel>
      <div className="flex items-center gap-4">
        <Button type="submit" isLoading={save.isPending} disabled={!isChanged || !name.trim()}>
          {t("action-save")}
        </Button>
        {save.isSuccess && !isChanged && (
          <span className="reveal-in text-fg-muted">{t("settings-saved")}</span>
        )}
        {save.isError && (
          <span role="alert" className="reveal-in text-danger">
            {errorMessage(save.error)}
          </span>
        )}
      </div>
    </form>
  );
}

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

/** Search sources and qBittorrent: read only, set in the environment. */
function AcquisitionPanel() {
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
