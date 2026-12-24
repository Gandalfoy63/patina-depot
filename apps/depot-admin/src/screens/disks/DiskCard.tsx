import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { Badge, Button, Progress } from "@patina/ui";
import { useMutation } from "@tanstack/react-query";
import {
  CircleAlert,
  CircleCheck,
  CircleHelp,
  Copy,
  FolderInput,
  HardDrive,
  Lock,
  type LucideIcon,
  Pause,
  Play,
  RefreshCw,
  Settings2,
  ShieldCheck,
  Unplug,
} from "lucide-react";
import { useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { formatBytes, formatDate } from "../../lib/format";
import { DiskOptions } from "./DiskOptions";
import { diskMode, isBusy, unlessRefused, useDiskChanged, useDiskError } from "./disk";

/** What the disk is doing, in one plain sentence. */
export function useDiskSentence() {
  const { t, locale } = useI18n();
  return (disk: ImportDisk): string => {
    const { activity, counts } = disk;
    if (!disk.is_available) return t("disk-now-unavailable");
    if (activity.kind === "scanning") return t("disk-now-scanning", { count: activity.files });
    if (activity.kind === "importing") {
      return t(diskMode(disk) === "move" ? "disk-now-moving" : "disk-now-copying", {
        title: activity.title,
      });
    }
    if (activity.kind === "failed") {
      return t(`disk-problem-${activity.code}`);
    }
    if (disk.is_scan_requested) return t("disk-now-starting");
    if (disk.asked_for > 0) return t("disk-now-asked", { count: disk.asked_for });
    if (!disk.is_automatic) return t("disk-now-paused");
    if (disk.scanned_at === null) return t("disk-now-starting");
    if (counts.ready > 0) return t("disk-now-ready", { count: counts.ready });
    return t("disk-now-done", { date: formatDate(disk.scanned_at, locale) });
  };
}

/** One disk: what is going on, and a way to pause it. */
export function DiskCard({ disk }: { disk: ImportDisk }) {
  const { t, locale } = useI18n();
  const errorMessage = useDiskError();
  const sentence = useDiskSentence();
  const changed = useDiskChanged(disk.name);
  const [isChoosing, setIsChoosing] = useState(false);
  const { activity, counts } = disk;
  const busy = isBusy(disk);
  const isMoving = diskMode(disk) === "move";

  const pause = useMutation({
    mutationFn: async (isPausing: boolean) => {
      await api.updateDisk(disk.name, { is_automatic: !isPausing });
      // Continuing looks through it at once, which also lifts the stop. A disk
      // that is away goes on when it is back.
      if (!isPausing) await unlessRefused(() => api.scanDisk(disk.name));
      else if (busy) await unlessRefused(() => api.stopDisk(disk.name));
    },
    onSettled: changed,
  });
  const scan = useMutation({ mutationFn: () => api.scanDisk(disk.name), onSuccess: changed });
  // A paused disk can still be at work on something the owner asked for.
  const stop = useMutation({ mutationFn: () => api.stopDisk(disk.name), onSettled: changed });
  const failure = pause.error ?? scan.error ?? stop.error;

  const facts: { icon: LucideIcon; tone: string; text: string; href?: string }[] = [
    {
      icon: CircleCheck,
      tone: "text-success",
      text: t("disk-count-imported", { count: counts.imported }),
      href: "#disk-history",
    },
  ];
  if (counts.to_answer > 0) {
    facts.push({
      icon: CircleHelp,
      tone: "text-warning",
      text: t("disk-count-questions", { count: counts.to_answer }),
      href: "#disk-questions",
    });
  }
  if (counts.failed > 0) {
    facts.push({
      icon: CircleAlert,
      tone: "text-danger",
      text: t("disk-count-failed", { count: counts.failed }),
      href: "#disk-failures",
    });
  }
  if (counts.duplicates > 0) {
    facts.push({
      icon: Copy,
      tone: "text-fg-muted",
      text: t("disk-count-duplicates", { count: counts.duplicates }),
      href: "#disk-duplicates",
    });
  }
  if (counts.left_alone > 0) {
    facts.push({
      icon: ShieldCheck,
      tone: "text-fg-muted",
      text: t("disk-count-left-alone", { count: counts.left_alone }),
      href: "#disk-left-alone",
    });
  }

  return (
    <article
      aria-label={disk.name}
      className="flex h-full flex-col gap-4 rounded-lg border border-border bg-surface p-4 sm:p-6"
    >
      <div className="flex flex-wrap items-start gap-x-4 gap-y-3">
        <HardDrive size={24} aria-hidden className="mt-0.5 shrink-0 text-fg-muted" />
        <div className="flex min-w-0 flex-1 basis-56 flex-col gap-1">
          <h2 className="break-words font-semibold text-lg">{disk.name}</h2>
          {disk.path !== disk.name && (
            <p className="break-all font-mono text-fg-subtle text-xs">{disk.path}</p>
          )}
        </div>
        <div className="flex flex-wrap gap-2">
          {!disk.is_available && (
            <Badge tone="danger" icon={Unplug}>
              {t("disk-unavailable")}
            </Badge>
          )}
          {!disk.is_automatic && (
            <Badge tone="warning" icon={Pause}>
              {t("disk-paused")}
            </Badge>
          )}
          <Badge icon={isMoving ? FolderInput : Copy}>
            {t(isMoving ? "disk-moves" : "disk-copies")}
          </Badge>
          {disk.is_available && !disk.is_writable && (
            <Badge icon={Lock}>{t("disk-read-only")}</Badge>
          )}
        </div>
      </div>

      <div className="flex flex-col gap-2">
        <p className={activity.kind === "failed" ? "text-danger" : "break-words"}>
          {sentence(disk)}
        </p>
        {busy && (
          <Progress
            label={sentence(disk)}
            value={
              activity.kind === "importing" && activity.total > 0
                ? activity.total_bytes > 0
                  ? activity.done_bytes / activity.total_bytes
                  : activity.done / activity.total
                : undefined
            }
          />
        )}
        {activity.kind === "importing" && (
          <p className="text-fg-muted tabular-nums">
            {t("disk-progress", {
              done: activity.done,
              total: activity.total,
              size: formatBytes(activity.done_bytes, locale),
              all: formatBytes(activity.total_bytes, locale),
            })}
          </p>
        )}
        {!disk.is_automatic && activity.kind === "importing" && (
          <p className="text-fg-muted">{t("disk-pausing")}</p>
        )}
        {!busy && disk.is_automatic && disk.is_available && disk.next_scan_at !== null && (
          <p className="text-fg-muted">
            {t("disk-next-scan", { date: formatDate(disk.next_scan_at, locale) })}
          </p>
        )}
        {disk.is_available && !disk.is_writable && (
          <p className="text-fg-muted">{t("disk-read-only-help")}</p>
        )}
      </div>

      <ul className="flex flex-wrap gap-x-6 gap-y-2 tabular-nums">
        {facts.map(({ icon: Icon, tone, text, href }) => (
          <li key={text}>
            <a href={href} className="flex items-center gap-2 rounded-sm hover:underline">
              <Icon size={16} className={`shrink-0 ${tone}`} aria-hidden />
              {text}
            </a>
          </li>
        ))}
      </ul>

      {failure && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(failure)}
        </p>
      )}
      <div className="mt-auto flex flex-wrap gap-3">
        <Button
          icon={disk.is_automatic ? Pause : Play}
          variant={disk.is_automatic ? "secondary" : "accent"}
          isLoading={pause.isPending}
          onClick={() => pause.mutate(disk.is_automatic)}
        >
          {t(disk.is_automatic ? "action-pause" : "action-continue")}
        </Button>
        {busy && !disk.is_automatic ? (
          <Button isLoading={stop.isPending} onClick={() => stop.mutate()}>
            {t("action-stop")}
          </Button>
        ) : (
          !busy && (
            <Button
              variant="ghost"
              icon={RefreshCw}
              disabled={!disk.is_available}
              isLoading={scan.isPending || disk.is_scan_requested}
              onClick={() => scan.mutate()}
            >
              {t("action-look-again")}
            </Button>
          )
        )}
        <Button variant="ghost" icon={Settings2} onClick={() => setIsChoosing(true)}>
          {t("action-disk-options")}
        </Button>
      </div>
      {isChoosing && <DiskOptions disk={disk} onClose={() => setIsChoosing(false)} />}
    </article>
  );
}
