import type { SettingField } from "@patina/bindings/SettingField";
import type { SettingsView } from "@patina/bindings/SettingsView";
import { Button } from "@patina/ui";
import { useQuery } from "@tanstack/react-query";
import { FolderPlus, FolderSearch, Info } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { keys } from "../../lib/queries";
import { FolderPicker } from "../disks/FolderPicker";
import { type Drafts, useDrafts } from "./drafts";

const STORAGE_PATHS = "storage_paths";
const IMPORT_DIR = "import_dir";
const RELEASED_DIR = "released_dir";
/** Where imported games go inside the import folder, unless another folder is set. */
const LIBRARY_IN_IMPORT = "library";
/** The Depot only reads these. */
const READ_ONLY_IS_FINE = [STORAGE_PATHS, "finished_dir"];
/** What changes for the files already there differs for each of these. */
const EXPLAINED = [STORAGE_PATHS, IMPORT_DIR, RELEASED_DIR, "tools_dir"];

const folderLines = (text: string): string[] =>
  text
    .split("\n")
    .map((line) => line.trim())
    .filter(Boolean);

/** Picks a folder of the shares tree in place of typing its path. */
export function FolderChoice({ field }: { field: SettingField }) {
  const { t } = useI18n();
  const { drafts, setDraft } = useDrafts();
  const disks = useQuery({ queryKey: keys.disks, queryFn: api.disks });
  const [isPicking, setIsPicking] = useState(false);
  const isFolder = field.kind === "folder" || field.kind === "folder_list";
  // The shares tree itself is mounted outside of it.
  if (!isFolder || field.name === "shares_dir") return null;

  const isList = field.kind === "folder_list";
  const saved = field.value ?? "";
  const draft = drafts[field.name];
  const current = draft === undefined ? saved : (draft ?? "");
  const choose = (path: string) => {
    const text = isList ? [...new Set([...folderLines(current), path])].join("\n") : path;
    setDraft(field.name, text === saved ? undefined : text);
  };
  // Without a value, imported games already go somewhere: inside the import folder.
  const isMoving =
    draft !== undefined &&
    current !== saved &&
    (saved !== "" || field.name === RELEASED_DIR) &&
    EXPLAINED.includes(field.name);
  return (
    <>
      {disks.data?.has_shares && (
        <Button
          size="sm"
          icon={isList ? FolderPlus : FolderSearch}
          aria-label={t("action-browse-named", { name: field.label })}
          onClick={() => setIsPicking(true)}
        >
          {t(isList ? "action-browse-add" : "action-browse")}
        </Button>
      )}
      {isMoving && (
        <p className="reveal-in flex items-start gap-2 text-fg-muted">
          <Info size={16} className="mt-0.5 shrink-0 text-info" aria-hidden />
          {t(`folder-change-${field.name}`)}
        </p>
      )}
      {isPicking && (
        <FolderPicker
          title={field.label}
          help={field.help}
          action={t("action-use-this-folder")}
          refusal={({ folder }) => {
            if (folder.path === "") return t("add-disk-open-first");
            return folder.is_writable || READ_ONLY_IS_FINE.includes(field.name)
              ? null
              : t("folder-not-writable");
          }}
          notes={({ folder }) =>
            folder.used_for.some((use) => use.kind === "disk") && (
              <p className="text-warning">{t("folder-is-disk")}</p>
            )
          }
          onChoose={async (folder) => choose(folder.full_path)}
          onClose={() => setIsPicking(false)}
        />
      )}
    </>
  );
}

/** Where imported games go, with these values. */
function releasedFolder(released: string, importFolder: string): string | null {
  if (released) return released;
  return importFolder ? `${importFolder.replace(/\/+$/, "")}/${LIBRARY_IN_IMPORT}` : null;
}

/**
 * The folder imported games went to, when these drafts choose another one. It
 * has to join the storage folders, or its games would leave the library.
 */
export function leftFolder(view: SettingsView, drafts: Drafts): string | null {
  const saved = (name: string) => view.settings.find((field) => field.name === name)?.value ?? "";
  const next = (name: string) => {
    const draft = drafts[name];
    return draft === undefined ? saved(name) : (draft ?? "").trim();
  };
  const before = releasedFolder(saved(RELEASED_DIR), saved(IMPORT_DIR));
  if (before === null) return null;
  // Turned off, or cleared back to a value only the server knows: also kept.
  if (before === releasedFolder(next(RELEASED_DIR), next(IMPORT_DIR))) return null;
  return folderLines(saved(STORAGE_PATHS)).includes(before) ? null : before;
}

/** The saved storage folders with `folder` among them. */
export function withStorageFolder(view: SettingsView, folder: string): string {
  const saved = view.settings.find((field) => field.name === STORAGE_PATHS)?.value ?? "";
  return [...folderLines(saved), folder].join("\n");
}

export { STORAGE_PATHS };
