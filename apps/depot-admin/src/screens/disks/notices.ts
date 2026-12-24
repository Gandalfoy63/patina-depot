import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { useEffect, useRef, useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { isSettled, useDisks } from "./disk";

type Permission = NotificationPermission | "unsupported";

const current = (): Permission =>
  typeof Notification === "undefined" ? "unsupported" : Notification.permission;

export const canAskToNotify = (permission: Permission) => permission === "default";

export function useNotifyPermission() {
  const [permission, setPermission] = useState<Permission>(current);
  const ask = () => void Notification.requestPermission().then(setPermission);
  return { permission, ask };
}

type Seen = { isSettled: boolean; imported: number; questions: number };

/** Tells the owner, from any page, when a disk is done and when questions wait. */
export function useDiskNotices() {
  const { t } = useI18n();
  // Read at each render: the owner can allow it on another page.
  const disks = useDisks({ isInBackground: current() === "granted" });
  const seen = useRef(new Map<string, Seen>());

  useEffect(() => {
    const notify = (disk: ImportDisk, imported: number) => {
      const questions = disk.counts.to_answer;
      const body = [
        t("disk-notice-imported", { count: imported }),
        questions > 0 ? t("disk-notice-questions", { count: questions }) : "",
      ];
      new Notification(t("disk-notice-title", { name: disk.name }), {
        body: body.filter(Boolean).join(" "),
        tag: `disk-${disk.name}`,
      });
    };
    for (const disk of disks.data?.disks ?? []) {
      const before = seen.current.get(disk.name);
      const settled = isSettled(disk);
      const { imported, to_answer: questions } = disk.counts;
      // Counts are kept from the last time it was done, so one notice sums it up.
      if (before && settled && !before.isSettled) {
        const more = Math.max(0, imported - before.imported);
        const isNews = more > 0 || questions > before.questions;
        if (isNews && current() === "granted") notify(disk, more);
      }
      if (!before || settled) {
        seen.current.set(disk.name, { isSettled: settled, imported, questions });
      } else {
        seen.current.set(disk.name, { ...before, isSettled: false });
      }
    }
  }, [disks.data, t]);
}
