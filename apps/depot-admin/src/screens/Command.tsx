import { Button } from "@patina/ui";
import { CircleCheck, Copy } from "lucide-react";
import { useI18n } from "../i18n/I18n";
import { useCopy } from "../lib/clipboard";

/** A command to run on the server, one per line, with a button to copy it. */
export function Command({
  label,
  help,
  command,
}: {
  label: string;
  help?: string;
  command: string;
}) {
  const { t } = useI18n();
  const { copy, state } = useCopy();
  return (
    <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between gap-3">
        <span className="font-semibold">{label}</span>
        <Button
          size="sm"
          variant="ghost"
          icon={state === "copied" ? CircleCheck : Copy}
          aria-label={t("action-copy-command-named", { name: label })}
          onClick={() => void copy(command)}
        >
          {t(state === "copied" ? "action-copied" : "action-copy-command")}
        </Button>
      </div>
      {help && <p className="text-fg-muted">{help}</p>}
      <code className="select-all whitespace-pre-wrap break-words rounded-md bg-canvas px-3 py-2 font-mono text-xs leading-normal">
        {command}
      </code>
      {state === "failed" && (
        <p role="status" className="reveal-in text-fg-muted">
          {t("copy-by-hand")}
        </p>
      )}
    </div>
  );
}
