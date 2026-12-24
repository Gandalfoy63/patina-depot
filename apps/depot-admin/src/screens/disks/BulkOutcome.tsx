import { IconButton } from "@patina/ui";
import { CircleAlert, CircleCheck, X } from "lucide-react";
import { useI18n } from "../../i18n/I18n";
import type { Outcome } from "./answering";

/** Names shown of the items that could not take their answer. */
const NAMES_SHOWN = 5;

/** What became of several answers given together. */
export function BulkOutcome({
  outcome: { answered, refused },
  onClose,
}: {
  outcome: Outcome;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const more = refused.length - NAMES_SHOWN;
  const isWhole = refused.length === 0;
  const Icon = isWhole ? CircleCheck : CircleAlert;
  return (
    <div
      role="status"
      className="reveal-in flex items-start gap-3 rounded-lg border border-border bg-surface p-4"
    >
      <Icon
        size={18}
        className={`mt-0.5 shrink-0 ${isWhole ? "text-success" : "text-danger"}`}
        aria-hidden
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <p>{t("disk-bulk-answered", { count: answered })}</p>
        {!isWhole && (
          <>
            <p className="text-danger">{t("disk-bulk-refused", { count: refused.length })}</p>
            <p className="break-all text-fg-muted">
              {refused.slice(0, NAMES_SHOWN).join(", ")}
              {more > 0 && ` ${t("disk-bulk-more", { count: more })}`}
            </p>
          </>
        )}
      </div>
      <IconButton icon={X} size="sm" label={t("action-close")} onClick={onClose} />
    </div>
  );
}
