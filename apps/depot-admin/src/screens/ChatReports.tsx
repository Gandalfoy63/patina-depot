import type { ChatReport } from "@patina/bindings/ChatReport";
import { Button, EmptyState, ErrorState, MotionList, Skeleton } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Flag, Trash2, X } from "lucide-react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const SKELETON_ROWS = 2;

/** Messages people reported: the only chat the owner reads. */
export function ChatReports() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const reports = useQuery({ queryKey: keys.chatReports, queryFn: api.chatReports });

  return (
    <>
      <header>
        <h1 className="text-2xl font-semibold">{t("nav-chat-reports")}</h1>
        <p className="text-fg-muted">{t("chat-reports-description")}</p>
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
          title={t("chat-reports-error")}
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
          empty={<EmptyState icon={Flag} title={t("chat-reports-empty")} />}
        >
          {(report) => <ReportCard report={report} />}
        </MotionList>
      )}
    </>
  );
}

function ReportCard({ report }: { report: ChatReport }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  // Resolves once the list is up to date: the button stays busy until the card leaves.
  const refresh = () => {
    void client.invalidateQueries({ queryKey: keys.dashboard });
    return client.invalidateQueries({ queryKey: keys.chatReports });
  };
  const dismiss = useMutation({
    mutationFn: () => api.dismissChatReport(report.id),
    onSuccess: refresh,
  });
  const remove = useMutation({
    mutationFn: () => api.removeChatMessage(report.message_id),
    onSuccess: refresh,
  });
  const failure = dismiss.error ?? remove.error;

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6">
      <header className="flex items-start gap-4">
        <div className="flex-1">
          <h2 className="text-lg font-semibold">
            {t("chat-report-between", {
              from: report.from.display_name,
              to: report.to.display_name,
            })}
          </h2>
          <p className="text-fg-muted">
            {t("chat-report-dates", {
              sent: formatDate(report.sent_at, locale),
              reported: formatDate(report.reported_at, locale),
            })}
          </p>
        </div>
        <Button
          variant="ghost"
          icon={X}
          isLoading={dismiss.isPending}
          disabled={remove.isPending}
          onClick={() => dismiss.mutate()}
        >
          {t("action-dismiss")}
        </Button>
        <Button
          variant="danger"
          icon={Trash2}
          isLoading={remove.isPending}
          disabled={dismiss.isPending || report.is_deleted}
          onClick={() => remove.mutate()}
        >
          {t("chat-report-delete")}
        </Button>
      </header>
      {report.is_deleted ? (
        <p className="text-fg-muted italic">{t("chat-report-already-deleted")}</p>
      ) : (
        <blockquote className="whitespace-pre-line rounded-md border border-border px-4 py-3">
          {report.body}
        </blockquote>
      )}
      <p className="text-fg-muted">{t("chat-report-mute-help")}</p>
      {failure && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(failure)}
        </p>
      )}
    </section>
  );
}
