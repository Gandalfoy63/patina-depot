import type { DuplicateFile } from "@patina/bindings/DuplicateFile";
import type { StorageReport } from "@patina/bindings/StorageReport";
import { Badge, Button, EmptyState, ErrorState, Skeleton } from "@patina/ui";
import { useQuery } from "@tanstack/react-query";
import { CircleAlert, Copy, HardDrive } from "lucide-react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";
import { Panel } from "./Dashboard";

/** Disk use per storage path, platform and game, and duplicate files. */
export function Storage() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const report = useQuery({ queryKey: keys.storage, queryFn: api.storage });

  return (
    <>
      <header>
        <h1 className="text-2xl font-semibold">{t("nav-storage")}</h1>
        <p className="text-fg-muted">{t("storage-description")}</p>
      </header>
      {report.isPending && (
        <div className="flex flex-col gap-4">
          <Skeleton className="h-32" />
          <Skeleton className="h-64" />
        </div>
      )}
      {report.isError && (
        <ErrorState
          title={t("storage-error")}
          message={errorMessage(report.error)}
          action={<Button onClick={() => void report.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {report.isSuccess && report.data.paths.length === 0 && (
        <EmptyState icon={HardDrive} title={t("storage-none")} />
      )}
      {report.isSuccess && report.data.paths.length > 0 && <StorageDetails report={report.data} />}
    </>
  );
}

function StorageDetails({ report }: { report: StorageReport }) {
  const { t, locale } = useI18n();
  return (
    <>
      <Panel title={t("storage-paths")}>
        <ul className="flex flex-col gap-3">
          {report.paths.map((path) => (
            <li key={path.health.path} className="flex flex-wrap items-center gap-3">
              <HardDrive size={18} className="text-fg-muted" aria-hidden />
              <span className="min-w-0 flex-1 truncate font-mono text-xs">{path.health.path}</span>
              <span className="text-fg-muted tabular-nums">
                {t("storage-path-games", {
                  count: path.game_count,
                  size: formatBytes(path.game_bytes, locale),
                })}
              </span>
              {path.health.is_available ? (
                path.health.free_bytes !== null &&
                path.health.total_bytes !== null && (
                  <span className="text-fg-muted tabular-nums">
                    {t("storage-free", {
                      free: formatBytes(path.health.free_bytes, locale),
                      total: formatBytes(path.health.total_bytes, locale),
                    })}
                  </span>
                )
              ) : (
                <Badge tone="danger" icon={CircleAlert}>
                  {t("storage-unavailable")}
                </Badge>
              )}
            </li>
          ))}
        </ul>
      </Panel>
      <div className="grid gap-6 lg:grid-cols-2">
        <Panel title={t("storage-platforms")}>
          <UsageList
            rows={report.platforms.map((platform) => ({
              key: platform.platform,
              label: t(`platform-${platform.platform}`),
              detail: t("storage-game-count", { count: platform.game_count }),
              bytes: platform.bytes,
            }))}
          />
        </Panel>
        <Panel title={t("storage-largest")}>
          <UsageList
            rows={report.games.map((game) => ({
              key: game.game_id,
              label: game.title,
              detail: [t(`platform-${game.platform}`), game.version].filter(Boolean).join(" · "),
              bytes: game.bytes,
            }))}
          />
        </Panel>
      </div>
      <Panel title={t("storage-duplicates")}>
        {report.duplicates.length === 0 ? (
          <p className="text-fg-muted">{t("storage-duplicates-none")}</p>
        ) : (
          <>
            <p className="text-fg-muted">
              {t("storage-duplicates-total", {
                size: formatBytes(report.duplicate_bytes, locale),
              })}
            </p>
            <ul className="flex flex-col divide-y divide-border">
              {report.duplicates.map((file) => (
                <DuplicateRow key={file.blake3} file={file} />
              ))}
            </ul>
          </>
        )}
      </Panel>
    </>
  );
}

type UsageRow = { key: string; label: string; detail: string; bytes: number };

function UsageList({ rows }: { rows: UsageRow[] }) {
  const { t, locale } = useI18n();
  if (rows.length === 0) return <p className="text-fg-muted">{t("storage-empty")}</p>;
  return (
    <ul className="flex flex-col divide-y divide-border">
      {rows.map((row) => (
        <li key={row.key} className="flex items-center gap-3 py-2">
          <div className="flex min-w-0 flex-1 flex-col">
            <span className="truncate">{row.label}</span>
            <span className="text-fg-muted text-xs">{row.detail}</span>
          </div>
          <span className="tabular-nums">{formatBytes(row.bytes, locale)}</span>
        </li>
      ))}
    </ul>
  );
}

function DuplicateRow({ file }: { file: DuplicateFile }) {
  const { t, locale } = useI18n();
  return (
    <li className="flex flex-col gap-2 py-3">
      <span className="flex items-center gap-2">
        <Copy size={16} className="text-fg-muted" aria-hidden />
        {t("storage-duplicate-copies", {
          count: file.copies.length,
          size: formatBytes(file.size_bytes, locale),
        })}
      </span>
      <ul className="flex flex-col gap-1 pl-6">
        {file.copies.map((copy) => (
          <li key={`${copy.game_id}/${copy.path}`} className="text-fg-muted">
            {copy.version ? `${copy.title} (${copy.version})` : copy.title}
            <span className="font-mono text-xs"> {copy.path}</span>
          </li>
        ))}
      </ul>
    </li>
  );
}
