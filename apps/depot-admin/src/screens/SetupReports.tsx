import type { SetupReport } from "@patina/bindings/SetupReport";
import { Button, EmptyState, ErrorState, MotionList, Skeleton } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, ClipboardCheck, X } from "lucide-react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const SKELETON_ROWS = 2;

export function SetupReports() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const reports = useQuery({ queryKey: keys.setupReports, queryFn: api.setupReports });

  return (
    <>
      <header>
        <h1 className="text-2xl font-semibold">{t("nav-setup-reports")}</h1>
        <p className="text-fg-muted">{t("setup-reports-description")}</p>
      </header>
      {reports.isPending && (
        <div className="flex flex-col gap-4">
          {Array.from({ length: SKELETON_ROWS }, (_, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
            <Skeleton key={index} className="h-32" />
          ))}
        </div>
      )}
      {reports.isError && (
        <ErrorState
          title={t("setup-reports-error")}
          message={errorMessage(reports.error)}
          action={<Button onClick={() => void reports.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {reports.isSuccess && (
        <MotionList
          items={reports.data}
          itemKey={(report) => report.id}
          className="flex flex-col gap-6"
          isStaggered
          empty={<EmptyState icon={ClipboardCheck} title={t("setup-reports-empty")} />}
        >
          {(report) => <ReportCard report={report} />}
        </MotionList>
      )}
    </>
  );
}

function ReportCard({ report }: { report: SetupReport }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  // Resolves once the list is up to date: the button stays busy until the card leaves.
  const refresh = () => {
    void client.invalidateQueries({ queryKey: keys.games });
    void client.invalidateQueries({ queryKey: keys.dashboard });
    return client.invalidateQueries({ queryKey: keys.setupReports });
  };
  const accept = useMutation({
    mutationFn: () => api.acceptSetupReport(report.id),
    onSuccess: refresh,
  });
  const dismiss = useMutation({
    mutationFn: () => api.dismissSetupReport(report.id),
    onSuccess: refresh,
  });
  const failure = accept.error ?? dismiss.error;

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6">
      <header className="flex items-start gap-4">
        <div className="flex-1">
          <h2 className="text-lg font-semibold">{report.game_title}</h2>
          <p className="text-fg-muted">
            {t("setup-report-from", {
              name: report.username ?? t("setup-report-deleted-user"),
              date: formatDate(report.created_at, locale),
            })}
          </p>
        </div>
        <Button
          variant="ghost"
          icon={X}
          isLoading={dismiss.isPending}
          disabled={accept.isPending}
          onClick={() => dismiss.mutate()}
        >
          {t("action-dismiss")}
        </Button>
        <Button
          icon={Check}
          isLoading={accept.isPending}
          disabled={dismiss.isPending}
          onClick={() => accept.mutate()}
        >
          {t("action-accept")}
        </Button>
      </header>
      <ol className="flex flex-col gap-2">
        {report.setup.steps.map((step, index) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: steps have no id; order is the identity
          <li key={index} className="flex flex-col rounded-md border border-border px-4 py-2">
            <span>
              {index + 1}.{" "}
              {step.kind === "winetricks"
                ? t("setup-winetricks", { verbs: step.verbs.join(" ") })
                : step.label}
            </span>
            {step.kind === "run" && (
              <span className="font-mono text-xs text-fg-muted">
                {[step.path, ...step.arguments].join(" ")}
              </span>
            )}
          </li>
        ))}
      </ol>
      <p className="text-fg-muted">{t("setup-report-accept-help")}</p>
      {failure && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(failure)}
        </p>
      )}
    </section>
  );
}
