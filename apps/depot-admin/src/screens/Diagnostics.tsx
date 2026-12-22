import type { CheckArea } from "@patina/bindings/CheckArea";
import type { CheckState } from "@patina/bindings/CheckState";
import type { DiagnosticCheck } from "@patina/bindings/DiagnosticCheck";
import type { DiagnosticsReport } from "@patina/bindings/DiagnosticsReport";
import type { LogLevel } from "@patina/bindings/LogLevel";
import type { LogLine } from "@patina/bindings/LogLine";
import {
  Badge,
  Button,
  cx,
  Dialog,
  EmptyState,
  ErrorState,
  Input,
  Select,
  Skeleton,
  Textarea,
} from "@patina/ui";
import { keepPreviousData, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ChevronDown,
  CircleAlert,
  CircleCheck,
  CircleX,
  Copy,
  type LucideIcon,
  RefreshCw,
  RotateCw,
  ScrollText,
  TriangleAlert,
  Wrench,
} from "lucide-react";
import { useEffect, useId, useState } from "react";
import { Link } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { useCopy } from "../lib/clipboard";
import { formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";
import { useRestart } from "./Restart";

const LOG_REFRESH_MS = 10_000;
const LOG_PAGE = 30;
const SEARCH_DELAY_MS = 300;
const ANY_LEVEL = "all";

const STATES: Record<CheckState, { icon: LucideIcon; className: string }> = {
  ok: { icon: CircleCheck, className: "text-success" },
  warning: { icon: TriangleAlert, className: "text-warning" },
  problem: { icon: CircleX, className: "text-danger" },
};

/** The section of Settings, or the page, where a finding is put right. */
const PLACES: Partial<Record<CheckArea, string>> = {
  start: "/settings",
  storage: "/settings/library",
  import: "/settings/imports",
  backup: "/settings/backups",
  disk_space: "/storage",
  public_address: "/settings/general",
  access_mode: "/settings/access",
  secrets: "/settings",
  discord_bot: "/settings/discord",
  wake_on_lan: "/settings/advanced",
};
/** Read at the start only: once mended on the server, the Depot has to start again. */
const MENDED_BY_RESTART: CheckArea[] = ["start", "import", "secrets"];
const DOWNLOAD_SERVICES = ["prowlarr", "torznab", "flaresolverr", "qbittorrent"];

function placeOf(check: DiagnosticCheck): string | undefined {
  if (check.area !== "service") return PLACES[check.area];
  const service = check.id.replace(/^service_/, "");
  if (service === "discord") return "/settings/discord";
  const section = DOWNLOAD_SERVICES.includes(service) ? "imports" : "metadata";
  return `/settings/${section}#${service}`;
}

/** What works, what does not and how to fix it, with the recent log. */
export function Diagnostics() {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const report = useQuery({
    queryKey: keys.diagnostics,
    queryFn: api.diagnostics,
    // Checks ask outside services: they run when asked, not on every visit.
    staleTime: Number.POSITIVE_INFINITY,
  });
  const again = useMutation({
    mutationFn: api.runDiagnostics,
    onSuccess: (fresh) => {
      client.setQueryData(keys.diagnostics, fresh);
      void client.invalidateQueries({ queryKey: ["log"] });
    },
  });
  const isRunning = report.isFetching || again.isPending;

  return (
    <>
      <header className="flex items-start justify-between gap-8">
        <div className="flex max-w-2xl min-w-0 flex-col gap-1">
          <h1 className="text-2xl font-semibold">{t("nav-diagnostics")}</h1>
          <p className="text-fg-muted">{t("diagnostics-description")}</p>
        </div>
        <div className="flex shrink-0 gap-3">
          <CopyReport isDisabled={!report.data} />
          <Button icon={RefreshCw} isLoading={isRunning} onClick={() => again.mutate()}>
            {t(isRunning ? "diagnostics-running" : "action-run-again")}
          </Button>
        </div>
      </header>
      {again.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(again.error)}
        </p>
      )}
      {report.isPending && (
        <div className="flex flex-col gap-4" aria-busy>
          <p role="status" className="text-fg-muted">
            {t("diagnostics-first-run")}
          </p>
          <Skeleton className="h-64" />
        </div>
      )}
      {report.isError && (
        <ErrorState
          title={t("diagnostics-error")}
          message={errorMessage(report.error)}
          action={<Button onClick={() => void report.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {report.isSuccess && (
        <Checks
          report={report.data}
          checkedAt={t("diagnostics-checked", {
            date: formatDate(report.data.checked_at, locale),
          })}
        />
      )}
      <Log />
    </>
  );
}

function Checks({ report, checkedAt }: { report: DiagnosticsReport; checkedAt: string }) {
  const { t } = useI18n();
  const [isShowingAll, setIsShowingAll] = useState(false);
  const passed = report.checks.filter((check) => check.state === "ok");
  const found = report.checks.filter((check) => check.state !== "ok");
  const problems = found.filter((check) => check.state === "problem").length;
  const { icon: Icon, className } = STATES[report.state];
  const counts = [
    ...(problems > 0 ? [t("diagnostics-problems", { count: problems })] : []),
    ...(found.length > problems
      ? [t("diagnostics-warnings", { count: found.length - problems })]
      : []),
  ];
  return (
    <section
      aria-labelledby="checks-title"
      className="flex flex-col rounded-lg border border-border bg-surface"
    >
      <div role="status" className="flex items-center gap-4 px-6 py-5">
        <Icon size={24} className={cx("shrink-0", className)} aria-hidden />
        <div className="flex min-w-0 flex-1 flex-col">
          <h2 id="checks-title" className="text-lg font-semibold">
            {t(`diagnostics-state-${report.state}`)}
          </h2>
          <p className="text-fg-muted">{[...counts, checkedAt].join(" · ")}</p>
        </div>
      </div>
      {found.length > 0 && (
        <ul className="divide-y divide-border border-border border-t px-6">
          {found.map((check) => (
            <CheckRow key={check.id} check={check} />
          ))}
        </ul>
      )}
      {passed.length > 0 && (
        <div className="border-border border-t">
          <button
            type="button"
            aria-expanded={isShowingAll}
            aria-controls="checks-passed"
            onClick={() => setIsShowingAll(!isShowingAll)}
            className="flex w-full items-center gap-2 rounded-b-lg px-6 py-4 text-left font-semibold text-fg-muted outline-none transition-colors duration-(--duration-fast) ease-standard hover:bg-surface-raised hover:text-fg focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-inset"
          >
            <span className="flex-1">{t("diagnostics-passed", { count: passed.length })}</span>
            <ChevronDown
              size={18}
              aria-hidden
              className={cx(
                "transition-transform duration-(--duration-base) ease-standard",
                isShowingAll && "rotate-180",
              )}
            />
          </button>
          <ul
            id="checks-passed"
            hidden={!isShowingAll}
            className="reveal-in divide-y divide-border border-border border-t px-6"
          >
            {passed.map((check) => (
              <CheckRow key={check.id} check={check} />
            ))}
          </ul>
        </div>
      )}
    </section>
  );
}

function CheckRow({ check }: { check: DiagnosticCheck }) {
  const { t } = useI18n();
  const [isOpen, setIsOpen] = useState(false);
  const detailsId = useId();
  const { icon: Icon, className } = STATES[check.state];
  const restart = useRestart();
  const place = check.state === "ok" ? undefined : placeOf(check);
  const canRestart = check.state !== "ok" && MENDED_BY_RESTART.includes(check.area);
  return (
    <li className="flex items-start gap-4 py-4">
      <Icon
        size={18}
        className={cx("mt-0.5 shrink-0", className)}
        role="img"
        aria-label={t(`check-state-${check.state}`)}
      />
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <h3 className="break-words font-semibold">{check.title}</h3>
        <p className="text-fg-muted">{check.summary}</p>
        {check.fix && (
          <p className="mt-1 flex items-start gap-2">
            <Wrench size={16} className="mt-0.5 shrink-0 text-fg-subtle" aria-hidden />
            {check.fix}
          </p>
        )}
        {isOpen && (
          <dl
            id={detailsId}
            className="reveal-in mt-2 grid grid-cols-[auto_minmax(0,1fr)] gap-x-6 gap-y-1 rounded-md bg-canvas px-4 py-3"
          >
            {check.details.map((detail) => (
              <div key={detail.label} className="contents">
                <dt className="text-fg-muted">{detail.label}</dt>
                <dd className="break-all tabular-nums">{detail.value}</dd>
              </div>
            ))}
          </dl>
        )}
      </div>
      <div className="flex shrink-0 items-center gap-3">
        {place && (
          <Link
            to={place}
            className="rounded-sm text-accent hover:underline"
            aria-label={t("diagnostics-open-named", { name: check.title })}
          >
            {t(place.startsWith("/settings") ? "diagnostics-open-settings" : "nav-storage")}
          </Link>
        )}
        {canRestart && (
          <Button size="sm" variant="ghost" icon={RotateCw} onClick={restart.open}>
            {t("action-restart")}
          </Button>
        )}
        {check.details.length > 0 && (
          <Button
            size="sm"
            variant="ghost"
            aria-expanded={isOpen}
            aria-controls={isOpen ? detailsId : undefined}
            aria-label={t("diagnostics-details-named", { name: check.title })}
            onClick={() => setIsOpen(!isOpen)}
          >
            {t("action-details")}
          </Button>
        )}
      </div>
    </li>
  );
}

/** Text for a bug report. The Depot leaves out secrets, names and addresses. */
function CopyReport({ isDisabled }: { isDisabled: boolean }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const { copy, state } = useCopy();
  const [isShown, setIsShown] = useState(false);
  const fetchText = useMutation({
    mutationFn: api.diagnosticsText,
    onSuccess: ({ text }) => copy(text),
  });
  useEffect(() => {
    if (state === "failed") setIsShown(true);
  }, [state]);
  return (
    <div className="flex flex-col items-end gap-1">
      <Button
        icon={state === "copied" ? CircleCheck : Copy}
        isLoading={fetchText.isPending}
        disabled={isDisabled}
        onClick={() => fetchText.mutate()}
      >
        {t(state === "copied" ? "diagnostics-report-copied" : "action-copy-report")}
      </Button>
      {fetchText.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(fetchText.error)}
        </p>
      )}
      <Dialog
        isOpen={isShown}
        size="lg"
        title={t("action-copy-report")}
        closeLabel={t("action-close")}
        onClose={() => setIsShown(false)}
      >
        <div className="flex flex-col gap-3">
          <p className="text-fg-muted">{t("diagnostics-copy-by-hand")}</p>
          <Textarea
            readOnly
            data-autofocus
            rows={16}
            aria-label={t("action-copy-report")}
            className="font-mono text-xs"
            value={fetchText.data?.text ?? ""}
            onFocus={(event) => event.target.select()}
          />
        </div>
      </Dialog>
    </div>
  );
}

function useSettled(value: string): string {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = window.setTimeout(() => setSettled(value), SEARCH_DELAY_MS);
    return () => window.clearTimeout(timer);
  }, [value]);
  return settled;
}

function Log() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const [level, setLevel] = useState<LogLevel | typeof ANY_LEVEL>(ANY_LEVEL);
  const [typed, setTyped] = useState("");
  const [isShowingAll, setIsShowingAll] = useState(false);
  const search = useSettled(typed.trim());
  const log = useQuery({
    queryKey: keys.log(level, search),
    queryFn: () => api.recentLog(level === ANY_LEVEL ? null : level, search),
    refetchInterval: LOG_REFRESH_MS,
    placeholderData: keepPreviousData,
  });
  const isFiltered = level !== ANY_LEVEL || search !== "";
  const lines = log.data ?? [];
  const shown = isShowingAll ? lines : lines.slice(0, LOG_PAGE);

  return (
    <section aria-labelledby="log-title" className="flex flex-col gap-4">
      <div className="flex flex-wrap items-end justify-between gap-4">
        <div className="flex max-w-xl flex-col gap-1">
          <h2 id="log-title" className="text-lg font-semibold">
            {t("log-title")}
          </h2>
          <p className="text-fg-muted">{t("log-description")}</p>
        </div>
        <div className="flex items-center gap-3">
          <Input
            type="search"
            className="w-56"
            aria-label={t("log-search")}
            placeholder={t("log-search")}
            value={typed}
            onChange={(event) => setTyped(event.target.value)}
          />
          <Select
            aria-label={t("log-level")}
            value={level}
            onChange={(value) => setLevel(value as LogLevel | typeof ANY_LEVEL)}
            options={[ANY_LEVEL, "warning", "error"].map((value) => ({
              value,
              label: t(`log-show-${value}`),
            }))}
          />
        </div>
      </div>
      <div className="rounded-lg border border-border bg-surface">
        {log.isPending && <Skeleton className="m-6 h-24" />}
        {log.isError && (
          <ErrorState
            title={t("log-error")}
            message={errorMessage(log.error)}
            action={<Button onClick={() => void log.refetch()}>{t("action-retry")}</Button>}
          />
        )}
        {log.isSuccess && lines.length === 0 && (
          <EmptyState
            className="py-8"
            icon={isFiltered ? ScrollText : CircleCheck}
            title={t(isFiltered ? "log-no-match" : "log-empty")}
          />
        )}
        {log.isSuccess && lines.length > 0 && (
          <ul className="divide-y divide-border">
            {shown.map((line) => (
              <LogRow key={line.id} line={line} />
            ))}
          </ul>
        )}
        {log.isSuccess && lines.length > LOG_PAGE && !isShowingAll && (
          <div className="border-border border-t p-3">
            <Button variant="ghost" onClick={() => setIsShowingAll(true)}>
              {t("log-show-more", { count: lines.length - LOG_PAGE })}
            </Button>
          </div>
        )}
      </div>
    </section>
  );
}

function LogRow({ line }: { line: LogLine }) {
  const { t, locale } = useI18n();
  const isError = line.level === "error";
  return (
    <li className="grid grid-cols-[10rem_7rem_minmax(0,1fr)] items-start gap-4 px-6 py-3">
      <time className="text-fg-muted tabular-nums">
        {new Date(line.at * 1000).toLocaleString(locale, {
          dateStyle: "short",
          timeStyle: "medium",
        })}
      </time>
      <span>
        <Badge tone={isError ? "danger" : "warning"} icon={isError ? CircleAlert : TriangleAlert}>
          {t(`log-level-name-${line.level}`)}
        </Badge>
      </span>
      <span className="flex min-w-0 flex-col gap-1">
        <span className="break-words font-mono text-xs leading-normal">{line.message}</span>
        <span className="break-all font-mono text-fg-subtle text-xs">{line.source}</span>
      </span>
    </li>
  );
}
