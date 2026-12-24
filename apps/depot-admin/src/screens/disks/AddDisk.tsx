import type { FolderListing } from "@patina/bindings/FolderListing";
import { Field, Input } from "@patina/ui";
import { useQueryClient } from "@tanstack/react-query";
import { Info, Lock, ShieldCheck } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { ApiError, api } from "../../lib/api";
import { keys } from "../../lib/queries";
import { FolderPicker } from "./FolderPicker";

/** Adds a folder as a disk. Choosing it is all it takes: the import starts by itself. */
export function AddDisk({ onClose }: { onClose: () => void }) {
  const { t } = useI18n();
  const client = useQueryClient();
  const [name, setName] = useState("");
  const refusal = ({ folder }: FolderListing) => {
    if (folder.can_be_disk) return null;
    if (folder.path === "") return t("add-disk-open-first");
    return t(folder.used_for.length > 0 ? "add-disk-used" : "add-disk-refused");
  };
  return (
    <FolderPicker
      title={t("add-disk-title")}
      help={t("add-disk-help")}
      action={t("action-add-this-folder")}
      refusal={refusal}
      notes={(listing) => <Notes listing={listing} />}
      onRefused={(error) =>
        error instanceof ApiError &&
        error.code === "conflict" && (
          <Field label={t("add-disk-name")} description={t("add-disk-name-help")}>
            {(id) => (
              <Input
                id={id}
                value={name}
                maxLength={80}
                onChange={(event) => setName(event.target.value)}
              />
            )}
          </Field>
        )
      }
      onChoose={async (folder) => {
        await api.addDisk(folder.path, name.trim() || null);
        void client.invalidateQueries({ queryKey: ["folders"] });
        await client.invalidateQueries({ queryKey: keys.disks });
      }}
      onClose={onClose}
    />
  );
}

function Notes({ listing }: { listing: FolderListing }) {
  const { t } = useI18n();
  return (
    <div className="fade-in flex flex-col gap-2 rounded-md bg-surface p-3">
      <p className="flex items-start gap-2">
        <Info size={16} className="mt-0.5 shrink-0 text-info" aria-hidden />
        {t(listing.folder.is_writable ? "add-disk-starts-move" : "add-disk-starts-copy")}
      </p>
      {!listing.folder.is_writable && (
        <p className="flex items-start gap-2">
          <Lock size={16} className="mt-0.5 shrink-0 text-fg-muted" aria-hidden />
          {t("disk-read-only-help")}
        </p>
      )}
      <div className="flex items-start gap-2">
        <ShieldCheck size={16} className="mt-0.5 shrink-0 text-success" aria-hidden />
        {listing.left_alone.length > 0 ? (
          <div className="flex min-w-0 flex-col gap-1">
            <p>{t("add-disk-left-alone")}</p>
            <ul className="list-disc pl-4 text-fg-muted">
              {listing.left_alone.map((reason) => (
                <li key={reason}>{t(`left-alone-${reason}`)}</li>
              ))}
            </ul>
          </div>
        ) : (
          <p>{t("disks-promise-saves")}</p>
        )}
      </div>
    </div>
  );
}
