import type { DiskMode } from "@patina/bindings/DiskMode";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { Button, cx, Dialog, IconButton } from "@patina/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { Folder, FolderX, Unlink, X } from "lucide-react";
import { useId, useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { keys } from "../../lib/queries";
import { diskMode, useDiskChanged, useDiskError } from "./disk";
import { FolderPicker } from "./FolderPicker";

const MODES: DiskMode[] = ["move", "copy"];

/** Move or copy, folders to skip, and forgetting the disk. */
export function DiskOptions({ disk, onClose }: { disk: ImportDisk; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useDiskError();
  const client = useQueryClient();
  const changed = useDiskChanged(disk.name);
  const group = useId();
  const [mode, setMode] = useState(diskMode(disk));
  const [skipped, setSkipped] = useState(disk.skipped_folders);
  const [isPicking, setIsPicking] = useState(false);
  const [isForgetting, setIsForgetting] = useState(false);
  // Nobody knows that of a disk that is away.
  const isReadOnly = disk.is_available && !disk.is_writable;
  const save = useMutation({
    mutationFn: () =>
      api.updateDisk(disk.name, {
        // A read only disk keeps what was chosen, for when it can be written to.
        mode: isReadOnly ? null : mode,
        skipped_folders: skipped,
      }),
    onSuccess: () => {
      void changed();
      onClose();
    },
  });
  const forget = useMutation({
    mutationFn: () => api.removeDisk(disk.name),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: keys.disks });
      void client.invalidateQueries({ queryKey: ["folders"] });
      void client.invalidateQueries({ queryKey: keys.dashboard });
      onClose();
    },
  });

  return (
    <>
      <Dialog
        isOpen
        title={t("disk-options-title", { name: disk.name })}
        closeLabel={t("action-close")}
        onClose={onClose}
        footer={
          <>
            <Button variant="ghost" onClick={onClose}>
              {t("action-cancel")}
            </Button>
            <Button variant="accent" isLoading={save.isPending} onClick={() => save.mutate()}>
              {t("action-save")}
            </Button>
          </>
        }
      >
        <div className="flex flex-col gap-6">
          <fieldset className="flex flex-col gap-2">
            <legend className="mb-2 font-semibold">{t("disk-mode")}</legend>
            {MODES.map((value) => (
              <label
                key={value}
                className={cx(
                  "flex items-start gap-3 rounded-md border p-3",
                  mode === value ? "border-accent" : "border-border",
                  value === "move" && isReadOnly && "opacity-50",
                )}
              >
                <input
                  type="radio"
                  name={group}
                  className="mt-0.5 size-4 shrink-0 accent-accent"
                  checked={mode === value}
                  disabled={value === "move" && isReadOnly}
                  onChange={() => setMode(value)}
                />
                <span className="flex flex-col">
                  <span className="font-semibold">{t(`disk-mode-${value}`)}</span>
                  <span className="text-fg-muted">{t(`disk-mode-${value}-help`)}</span>
                </span>
              </label>
            ))}
            {isReadOnly && <p className="text-fg-muted">{t("disk-read-only-help")}</p>}
            {!disk.is_available && <p className="text-fg-muted">{t("disk-options-away")}</p>}
          </fieldset>

          <section aria-labelledby={`${group}-skipped`} className="flex flex-col gap-3">
            <div className="flex flex-col gap-1">
              <h3 id={`${group}-skipped`} className="font-semibold">
                {t("disk-skipped")}
              </h3>
              <p className="text-fg-muted">{t("disk-skipped-help")}</p>
            </div>
            {skipped.length > 0 && (
              <ul className="flex flex-col divide-y divide-border rounded-md border border-border">
                {skipped.map((folder) => (
                  <li key={folder} className="flex items-center gap-3 py-1 pr-1 pl-3">
                    <Folder size={16} className="shrink-0 text-fg-muted" aria-hidden />
                    <span className="min-w-0 flex-1 break-all">{folder}</span>
                    <IconButton
                      icon={X}
                      size="sm"
                      label={t("action-stop-skipping", { folder })}
                      onClick={() => setSkipped(skipped.filter((other) => other !== folder))}
                    />
                  </li>
                ))}
              </ul>
            )}
            <Button
              icon={FolderX}
              className="self-start"
              disabled={!disk.is_available}
              onClick={() => setIsPicking(true)}
            >
              {t("action-skip-folder")}
            </Button>
          </section>

          <section className="flex flex-col items-start gap-3 border-t border-border pt-4">
            <p className="text-fg-muted">{t("disk-forget-help")}</p>
            <Button
              variant="danger"
              icon={Unlink}
              isLoading={forget.isPending}
              onClick={() => (isForgetting ? forget.mutate() : setIsForgetting(true))}
            >
              {t(isForgetting ? "action-forget-disk-confirm" : "action-forget-disk")}
            </Button>
          </section>
          {(save.isError || forget.isError) && (
            <p role="alert" className="reveal-in text-danger">
              {errorMessage(save.error ?? forget.error)}
            </p>
          )}
        </div>
      </Dialog>
      {isPicking && (
        <FolderPicker
          title={t("skip-folder-title")}
          help={t("skip-folder-help", { name: disk.name })}
          action={t("action-skip-this-folder")}
          top={disk.path}
          refusal={({ folder }) => (folder.path === disk.path ? t("skip-folder-open-first") : null)}
          onChoose={async (folder) => {
            const inside = folder.path.slice(disk.path.length).replace(/^\//, "");
            setSkipped((current) => [...new Set([...current, inside])]);
          }}
          onClose={() => setIsPicking(false)}
        />
      )}
    </>
  );
}
