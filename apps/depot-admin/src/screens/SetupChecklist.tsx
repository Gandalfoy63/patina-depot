import type { ChecklistStep } from "@patina/bindings/ChecklistStep";
import type { ChecklistStepStatus } from "@patina/bindings/ChecklistStepStatus";
import { Badge, Button, cx } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ChevronRight, Circle, CircleCheck, EyeOff } from "lucide-react";
import { Link } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { keys, useErrorMessage } from "../lib/queries";

const PLACES: Record<ChecklistStep, string> = {
  public_address: "/settings/general",
  games: "/settings/library",
  backups: "/settings/backups",
  people: "/users",
  services: "/settings/metadata",
};

/** What is left to do on a new Depot, until it is done or hidden. */
export function SetupChecklist() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const setup = useQuery({ queryKey: keys.setup, queryFn: api.setup });
  const hide = useMutation({
    mutationFn: () => api.hideSetup(true),
    onSuccess: (saved) => client.setQueryData(keys.setup, saved),
  });
  if (setup.isError) {
    return (
      <p role="alert" className="flex flex-wrap items-center gap-3 text-danger">
        {t("setup-error")} {errorMessage(setup.error)}
        <Button size="sm" onClick={() => void setup.refetch()}>
          {t("action-retry")}
        </Button>
      </p>
    );
  }
  // Nothing while it loads: most visits have no checklist to show.
  if (!setup.data || setup.data.is_done || setup.data.is_hidden) return null;
  const needed = setup.data.steps.filter((step) => !step.is_optional);
  const done = needed.filter((step) => step.is_done).length;

  return (
    <section
      aria-labelledby="setup-title"
      className="flex flex-col rounded-lg border border-border bg-surface"
    >
      <header className="flex items-start justify-between gap-4 px-6 py-5">
        <div className="flex flex-col gap-1">
          <h2 id="setup-title" className="text-lg font-semibold">
            {t("setup-title")}
          </h2>
          <p className="text-fg-muted">{t("setup-progress", { done, total: needed.length })}</p>
        </div>
        <Button
          variant="ghost"
          size="sm"
          icon={EyeOff}
          isLoading={hide.isPending}
          onClick={() => hide.mutate()}
        >
          {t("action-hide")}
        </Button>
      </header>
      {hide.isError && (
        <p role="alert" className="reveal-in px-6 pb-4 text-danger">
          {errorMessage(hide.error)}
        </p>
      )}
      <ol className="divide-y divide-border border-border border-t">
        {setup.data.steps.map((step) => (
          <Step key={step.step} step={step} hasStorageFolder={setup.data.has_storage_folder} />
        ))}
      </ol>
    </section>
  );
}

function Step({
  step: { step, is_done, is_optional },
  hasStorageFolder,
}: {
  step: ChecklistStepStatus;
  hasStorageFolder: boolean;
}) {
  const { t } = useI18n();
  const Icon = is_done ? CircleCheck : Circle;
  // The folder is chosen: what is left is to fill it, and to press the button
  // at the top of this very page.
  const isOnServer = step === "games" && !is_done && hasStorageFolder;
  const content = (
    <>
      <Icon
        size={20}
        role="img"
        aria-label={t(is_done ? "setup-step-done" : "setup-step-open")}
        className={cx("shrink-0", is_done ? "text-success" : "text-fg-subtle")}
      />
      <span className="flex min-w-0 flex-1 flex-col gap-1">
        <span className={cx("font-semibold", is_done && "text-fg-muted")}>
          {t(`setup-step-${step}`)}
        </span>
        {!is_done && (
          <span className="text-fg-muted">
            {t(isOnServer ? "setup-step-games-layout" : `setup-step-${step}-help`)}
          </span>
        )}
      </span>
      {is_optional && !is_done && <Badge>{t("setup-optional")}</Badge>}
    </>
  );
  if (isOnServer) return <li className="flex items-center gap-4 px-6 py-4">{content}</li>;
  return (
    <li>
      <Link
        to={PLACES[step]}
        className="flex items-center gap-4 rounded-lg px-6 py-4 outline-none transition-colors duration-(--duration-fast) ease-standard hover:bg-surface-raised focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-inset"
      >
        {content}
        <ChevronRight size={18} className="shrink-0 text-fg-subtle" aria-hidden />
      </Link>
    </li>
  );
}
