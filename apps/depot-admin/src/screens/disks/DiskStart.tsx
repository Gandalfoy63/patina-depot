import { Field, Input } from "@patina/ui";
import { useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { Command } from "../Command";

const EXAMPLE_FOLDER = "/smb";

/** A double-quoted YAML value. Compose reads `$` as a variable unless doubled. */
function quoted(text: string): string {
  return JSON.stringify(text.replaceAll("$", "$$$$"));
}

/** Shown until the Depot sees the owner's shares: the one thing to add, once. */
export function DiskStart() {
  const { t } = useI18n();
  const [folder, setFolder] = useState("");
  const volume = [
    "      - type: bind",
    `        source: ${quoted(folder.trim() || EXAMPLE_FOLDER)}`,
    "        target: /shares",
    "        bind:",
    "          propagation: rslave",
  ].join("\n");

  return (
    <section
      aria-labelledby="disk-start-title"
      className="fade-in flex flex-col gap-6 rounded-lg border border-border bg-surface p-4 sm:p-6"
    >
      <div className="flex max-w-3xl flex-col gap-2">
        <h2 id="disk-start-title" className="text-lg font-semibold">
          {t("disk-start-title")}
        </h2>
        <p className="text-fg-muted">{t("disk-start-why")}</p>
      </div>
      <Field label={t("disk-start-folder")} description={t("disk-start-folder-help")}>
        {(id) => (
          <Input
            id={id}
            className="max-w-md font-mono"
            value={folder}
            placeholder={EXAMPLE_FOLDER}
            spellCheck={false}
            autoCapitalize="none"
            onChange={(event) => setFolder(event.target.value)}
          />
        )}
      </Field>
      <Command label={t("disk-start-volume")} help={t("disk-start-volume-help")} command={volume} />
      <Command
        label={t("disk-start-apply")}
        help={t("disk-start-apply-help")}
        command="docker compose up -d"
      />
      <p className="text-fg-muted">{t("disk-start-rights")}</p>
    </section>
  );
}
