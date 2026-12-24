import type { HealthAlert } from "@patina/bindings/HealthAlert";
import { Badge, Button, EmptyState, ErrorState, MotionList, Skeleton } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Archive,
  Bell,
  CircleAlert,
  CircleCheck,
  HardDrive,
  RefreshCw,
  TriangleAlert,
  Users as UsersIcon,
} from "lucide-react";
import { type ReactNode, useEffect, useMemo, useRef, useState } from "react";
import { Link } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatBytes, formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";
import { useDiskSentence } from "./disks/DiskCard";
import { useDisks } from "./disks/disk";
import { useMetadata } from "./GameMetadata";
import { SetupChecklist } from "./SetupChecklist";

const SCANNING_REFRESH_MS = 2_000;
/** Alerts reach an open page within this time. */
const ALERT_REFRESH_MS = 60_000;

export function Dashboard() {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const dashboard = useQuery({
    queryKey: keys.dashboard,
    queryFn: api.dashboard,
    refetchInterval: (query) =>
      query.state.data?.library.is_scanning ? SCANNING_REFRESH_MS : ALERT_REFRESH_MS,
  });
  const disks = useDisks();
  const metadata = useMetadata();
  const scan = useMutation({
    mutationFn: api.scan,
    onSuccess: () => void client.invalidateQueries({ queryKey: keys.dashboard }),
  });

  const header = (
    <header className="flex items-center justify-between gap-4">
      <h1 className="text-2xl font-semibold">{t("nav-dashboard")}</h1>
      <Button
        icon={RefreshCw}
        isLoading={scan.isPending || dashboard.data?.library.is_scanning}
        onClick={() => scan.mutate()}
      >
        {dashboard.data?.library.is_scanning ? t("library-scanning") : t("action-scan")}
      </Button>
    </header>
  );

  if (dashboard.isPending) {
    return (
      <>
        {header}
        <div className="grid gap-4 sm:grid-cols-3">
          {[0, 1, 2].map((index) => (
            <Skeleton key={index} className="h-24" />
          ))}
        </div>
        <Skeleton className="h-64" />
      </>
    );
  }
  if (dashboard.isError) {
    return (
      <>
        {header}
        <ErrorState
          title={t("dashboard-error")}
          message={errorMessage(dashboard.error)}
          action={<Button onClick={() => void dashboard.refetch()}>{t("action-retry")}</Button>}
        />
      </>
    );
  }

  const { users, popular, pending, library, game_count, library_bytes, alerts, backup } =
    dashboard.data;
  const unrecognised = metadata.data?.unrecognised ?? 0;
  const waiting = (disks.data?.disks ?? []).flatMap(({ name, counts }) => [
    {
      count: counts.to_answer,
      label: t("pending-disk-questions", { name, count: counts.to_answer }),
      to: "/disks#disk-questions",
    },
    {
      count: counts.failed,
      label: t("pending-disk-failures", { name, count: counts.failed }),
      to: "/disks#disk-failures",
    },
  ]);
  const todo = [
    ...waiting,
    {
      count: pending.requests_to_approve,
      label: t("pending-requests", { count: pending.requests_to_approve }),
      to: "/requests",
    },
    {
      count: pending.games_to_review,
      label: t("pending-review", { count: pending.games_to_review }),
      to: "/games?status=review",
    },
    {
      count: pending.games_without_executable,
      label: t("pending-executable", { count: pending.games_without_executable }),
      to: "/games?status=review",
    },
    {
      count: pending.setup_reports,
      label: t("pending-setup-reports", { count: pending.setup_reports }),
      to: "/setup-reports",
    },
    {
      count: unrecognised,
      label: t("pending-unrecognised", { count: unrecognised }),
      to: "/games?status=unrecognised",
    },
  ].filter((item) => item.count > 0);

  return (
    <>
      {header}
      {scan.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(scan.error)}
        </p>
      )}
      <SetupChecklist />
      <div className="grid gap-4 sm:grid-cols-3">
        <Stat label={t("stat-games")} value={game_count.toLocaleString(locale)} />
        <Stat label={t("stat-library-size")} value={formatBytes(library_bytes, locale)} />
        <Stat
          label={t("stat-last-scan")}
          value={library.last_scan_at ? formatDate(library.last_scan_at, locale) : t("never")}
          detail={
            library.files_to_hash > 0
              ? t("files-to-hash", { count: library.files_to_hash })
              : undefined
          }
        />
      </div>

      {alerts.length > 0 && <Alerts alerts={alerts} />}

      <Panel title={t("panel-to-do")}>
        {todo.length === 0 ? (
          <p className="fade-in flex items-center gap-2 text-fg-muted">
            <CircleCheck size={16} className="text-success" aria-hidden />
            {t("pending-none")}
          </p>
        ) : (
          <ul className="flex flex-col gap-2">
            {todo.map((item) => (
              <li key={item.to + item.label}>
                <Link
                  to={item.to}
                  className="flex items-center gap-2 rounded-md text-accent hover:underline"
                >
                  <TriangleAlert size={16} className="text-warning" aria-hidden />
                  {item.label}
                </Link>
              </li>
            ))}
          </ul>
        )}
      </Panel>

      <DiskNews />

      <Panel title={t("panel-storage")}>
        {library.storage.length === 0 ? (
          <p className="text-fg-muted">
            {t("storage-none")}{" "}
            <Link to="/settings/library" className="rounded-sm text-accent hover:underline">
              {t("storage-choose-folder")}
            </Link>
          </p>
        ) : (
          <ul className="flex flex-col gap-3">
            {library.storage.map((storage) => (
              <li key={storage.path} className="flex items-center gap-3">
                <HardDrive size={18} className="text-fg-muted" aria-hidden />
                <span className="flex-1 truncate font-mono text-xs">{storage.path}</span>
                {storage.is_available ? (
                  <Badge tone="success" icon={CircleCheck}>
                    {storage.free_bytes !== null && storage.total_bytes !== null
                      ? t("storage-free", {
                          free: formatBytes(storage.free_bytes, locale),
                          total: formatBytes(storage.total_bytes, locale),
                        })
                      : t("storage-available")}
                  </Badge>
                ) : (
                  <Badge tone="danger" icon={CircleAlert}>
                    {t("storage-unavailable")}
                  </Badge>
                )}
              </li>
            ))}
          </ul>
        )}
        {library.failures.length > 0 && (
          <div className="mt-4 flex flex-col gap-2">
            <p className="flex items-center gap-2 text-warning">
              <TriangleAlert size={16} aria-hidden />
              {t("scan-failures", { count: library.failures.length })}
            </p>
            <ul className="flex flex-col gap-1 font-mono text-xs text-fg-muted">
              {library.failures.map((failure) => (
                <li key={failure}>{failure}</li>
              ))}
            </ul>
          </div>
        )}
      </Panel>

      <Panel title={t("panel-backups")}>
        {backup.is_enabled ? (
          <p className="flex items-center gap-2">
            <Archive size={16} className="text-fg-muted" aria-hidden />
            {t("backups-schedule", { hours: backup.interval_hours, keep: backup.keep })}{" "}
            {backup.last_backup_at
              ? t("backups-last", { date: formatDate(backup.last_backup_at, locale) })
              : t("backups-none-yet")}
          </p>
        ) : (
          <p className="text-fg-muted">
            {t("backups-off")}{" "}
            <Link to="/settings/backups" className="rounded-sm text-accent hover:underline">
              {t("backups-choose-folder")}
            </Link>
          </p>
        )}
      </Panel>

      <div className="grid gap-4 lg:grid-cols-2">
        <Panel title={t("panel-activity")}>
          {users.length === 0 ? (
            <EmptyState
              icon={UsersIcon}
              title={t("users-empty")}
              className="py-6"
              action={
                <Link className="text-accent hover:underline" to="/users">
                  {t("action-add-user")}
                </Link>
              }
            />
          ) : (
            <table className="w-full text-left">
              <thead className="text-fg-muted">
                <tr>
                  <th className="pb-2 font-semibold">{t("column-user")}</th>
                  <th className="pb-2 font-semibold">{t("column-last-seen")}</th>
                  <th className="pb-2 text-right font-semibold">{t("column-downloaded")}</th>
                </tr>
              </thead>
              <tbody>
                {users.map((user) => (
                  <tr key={user.user_id} className="border-t border-border">
                    <td className="py-2">{user.display_name}</td>
                    <td className="py-2 text-fg-muted">
                      {user.last_seen_at ? formatDate(user.last_seen_at, locale) : t("never")}
                    </td>
                    <td className="py-2 text-right tabular-nums">
                      {formatBytes(user.bytes_30_days, locale)}
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </Panel>
        <Panel title={t("panel-popular")}>
          {popular.length === 0 ? (
            <p className="text-fg-muted">{t("popular-empty")}</p>
          ) : (
            <ol className="flex flex-col gap-2">
              {popular.map((game) => (
                <li key={game.game_id} className="flex items-center justify-between gap-3">
                  <span className="truncate">{game.title}</span>
                  <span className="text-fg-muted tabular-nums">
                    {t("downloaders", { count: game.downloaders })}
                  </span>
                </li>
              ))}
            </ol>
          )}
        </Panel>
      </div>
    </>
  );
}

/** What each import disk is doing, and what it brought. */
function DiskNews() {
  const { t } = useI18n();
  const sentence = useDiskSentence();
  const disks = useDisks();
  if (!disks.data || disks.data.disks.length === 0) return null;
  return (
    <Panel title={t("nav-disks")}>
      <ul className="flex flex-col gap-3">
        {disks.data.disks.map((disk) => (
          <li key={disk.name} className="flex items-start gap-3">
            <HardDrive size={18} className="mt-0.5 shrink-0 text-fg-muted" aria-hidden />
            <div className="flex min-w-0 flex-col">
              <Link
                to="/disks"
                className="self-start break-all rounded-sm font-semibold text-accent hover:underline"
              >
                {disk.name}
              </Link>
              <span className="break-words">{sentence(disk)}</span>
              <span className="text-fg-muted tabular-nums">
                {t("disk-count-imported", { count: disk.counts.imported })}
              </span>
            </div>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

function Stat({ label, value, detail }: { label: string; value: string; detail?: string }) {
  return (
    <div className="flex flex-col gap-1 rounded-lg border border-border bg-surface p-4">
      <span className="text-fg-muted">{label}</span>
      {/* A new key replays the entrance: a rescan's numbers rise into place. */}
      <span key={value} className="swap-in text-xl font-semibold tabular-nums">
        {value}
      </span>
      {detail && <span className="text-fg-muted">{detail}</span>}
    </div>
  );
}

export function Panel({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6">
      <h2 className="text-lg font-semibold">{title}</h2>
      {children}
    </section>
  );
}

/** `diskNames`: an import that failed is about a whole disk when it has the name of one. */
function alertText(
  alert: HealthAlert,
  diskNames: readonly string[],
  t: ReturnType<typeof useI18n>["t"],
): string {
  if (alert.kind === "import_failed" && diskNames.includes(alert.subject)) {
    return t("alert-disk-import_failed", { subject: alert.subject });
  }
  return t(`alert-${alert.kind}`, { subject: alert.subject });
}

/** Open alerts, and browser notifications for new ones while the page is open. */
function Alerts({ alerts }: { alerts: HealthAlert[] }) {
  const { t } = useI18n();
  const disks = useDisks();
  const diskNames = useMemo(() => disks.data?.disks.map(({ name }) => name) ?? [], [disks.data]);
  const canNotify = typeof Notification !== "undefined";
  const [permission, setPermission] = useState(canNotify ? Notification.permission : "denied");
  const seen = useRef<Set<number> | null>(null);

  useEffect(() => {
    // The first list is what the owner sees on arrival: only later ones notify.
    if (seen.current === null) {
      seen.current = new Set(alerts.map((alert) => alert.id));
      return;
    }
    for (const alert of alerts) {
      if (seen.current.has(alert.id)) continue;
      seen.current.add(alert.id);
      if (permission === "granted")
        new Notification(t("app-title"), { body: alertText(alert, diskNames, t) });
    }
  }, [alerts, diskNames, permission, t]);

  return (
    <section
      aria-labelledby="alerts-heading"
      className="flex flex-col gap-3 rounded-lg border border-warning bg-surface p-6"
    >
      <div className="flex items-center justify-between gap-4">
        <h2 id="alerts-heading" className="flex items-center gap-2 text-lg font-semibold">
          <TriangleAlert size={18} className="text-warning" aria-hidden />
          {t("panel-alerts")}
        </h2>
        {canNotify && permission === "default" && (
          <Button
            size="sm"
            icon={Bell}
            onClick={() => void Notification.requestPermission().then(setPermission)}
          >
            {t("action-notify")}
          </Button>
        )}
      </div>
      <MotionList
        as="ul"
        items={alerts}
        itemKey={(alert) => alert.id}
        className="flex flex-col gap-2"
      >
        {(alert) => (
          <li className="flex items-start gap-2">
            <CircleAlert size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
            <span className="break-all">{alertText(alert, diskNames, t)}</span>
          </li>
        )}
      </MotionList>
    </section>
  );
}
