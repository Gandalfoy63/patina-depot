import type { DepotRun } from "@patina/bindings/DepotRun";
import type { SettingGroup } from "@patina/bindings/SettingGroup";
import { Button, cx, Dialog, Progress } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CircleCheck,
  Clock,
  Info,
  LoaderCircle,
  PencilLine,
  RotateCw,
  TriangleAlert,
} from "lucide-react";
import { createContext, type ReactNode, useContext, useMemo, useState } from "react";
import { Link } from "react-router";
import { useI18n } from "../i18n/I18n";
import { ApiError, api } from "../lib/api";
import { keys, useErrorMessage } from "../lib/queries";
import { Command } from "./Command";
import { ACCESS_MODE, isGroupEdited, useDrafts } from "./settings/drafts";
import { ProxyWarning, TRUSTED_PROXY } from "./settings/TrustedProxy";

const POLL_MS = 1_000;
/** Longer than the Depot takes to close connections, stop its work and bind its port. */
const PATIENCE_MS = 90_000;
const IDLE_REFRESH_MS = 60_000;
const OPEN_REFRESH_MS = 2_000;
/** Changing it or the access mode can put the page out of reach; the Depot then undoes it by itself. */
const RISKY = TRUSTED_PROXY;
const CONFIRM_MINUTES = 10;

/** The restart did not end as hoped: no answer in time, or answers that keep this page out. */
class RestartFailure extends Error {
  readonly reason: "late" | "shut_out";
  constructor(reason: "late" | "shut_out") {
    super(reason);
    this.reason = reason;
  }
}

const sleep = (ms: number) => new Promise((resolve) => window.setTimeout(resolve, ms));
const isNewRun = (run: DepotRun, before: DepotRun) =>
  run.number !== before.number || run.started_at !== before.started_at;

/**
 * Asks until another start of the Depot answers. No answer is expected
 * meanwhile. While imports hold the restart back, the patience starts over.
 */
async function waitForNewRun(before: DepotRun, onWait: (imports: number) => void) {
  let deadline = Date.now() + PATIENCE_MS;
  while (Date.now() < deadline) {
    await sleep(POLL_MS);
    try {
      const run = await api.pollRun();
      if (isNewRun(run, before)) return;
      onWait(run.active_imports);
      if (run.active_imports > 0) deadline = Date.now() + PATIENCE_MS;
    } catch (error) {
      if (!(error instanceof ApiError)) throw error;
      onWait(0);
      if (error.code === "forbidden") throw new RestartFailure("shut_out");
      // It answers again; the session query then shows the sign-in form.
      if (error.code === "unauthorized") return;
    }
  }
  throw new RestartFailure("late");
}

type RestartValue = { isNeeded: boolean; open: () => void };
const RestartContext = createContext<RestartValue | null>(null);

export function useRestart(): RestartValue {
  const value = useContext(RestartContext);
  if (!value) throw new Error("useRestart is used outside RestartProvider.");
  return value;
}

type Order = { before: DepotRun; evenIfBusy: boolean; isAsked: boolean };

/** The restart dialog, and the banner while a saved change waits for a restart. */
export function RestartProvider({ children }: { children: (banner: ReactNode) => ReactNode }) {
  const client = useQueryClient();
  const [isOpen, setIsOpen] = useState(false);
  const [waitingImports, setWaitingImports] = useState(0);
  const restart = useMutation({
    mutationFn: async ({ before, evenIfBusy, isAsked }: Order) => {
      setWaitingImports(0);
      if (!isAsked) await api.restart(evenIfBusy);
      await waitForNewRun(before, setWaitingImports);
    },
    onSuccess: () => {
      // Every page and the checks describe the run that ended.
      client.removeQueries({ queryKey: keys.diagnostics });
      return client.invalidateQueries();
    },
  });
  const run = useQuery({
    queryKey: keys.run,
    queryFn: api.run,
    // The restart asks by itself.
    enabled: !restart.isPending,
    refetchInterval: isOpen ? OPEN_REFRESH_MS : IDLE_REFRESH_MS,
  });

  const isNeeded = run.data?.needs_restart ?? false;
  const { isPending, reset } = restart;
  const value = useMemo(
    () => ({
      isNeeded,
      open: () => {
        // How an earlier restart ended says nothing about this one.
        if (!isPending) reset();
        void client.invalidateQueries({ queryKey: keys.run });
        setIsOpen(true);
      },
    }),
    [isNeeded, isPending, reset, client],
  );
  // It ended while the dialog was closed: closing the dialog later resets it.
  const hasUnseenEnd = !isOpen && (restart.isSuccess || restart.isError);
  const close = () => {
    setIsOpen(false);
    if (!restart.isPending) restart.reset();
  };

  return (
    <RestartContext value={value}>
      {children(
        <>
          {hasUnseenEnd && (
            <EndNotice
              isBack={restart.isSuccess}
              onShow={() => setIsOpen(true)}
              onDismiss={restart.reset}
            />
          )}
          {(isNeeded || restart.isPending) && (
            <Banner isRestarting={restart.isPending} onOpen={value.open} />
          )}
        </>,
      )}
      {isOpen && run.data && (
        <RestartDialog
          run={run.data}
          restart={restart}
          waitingImports={waitingImports}
          onClose={close}
        />
      )}
    </RestartContext>
  );
}

/** The labels of what waits for a restart. */
function useWaiting() {
  const { t } = useI18n();
  const view = useQuery({ queryKey: keys.settingValues, queryFn: api.settingValues });
  const depot = useQuery({ queryKey: keys.settings, queryFn: api.settings });
  const fields = view.data?.settings.filter((field) => field.needs_restart) ?? [];
  const isModeWaiting =
    depot.data !== undefined && depot.data.access_mode !== depot.data.running_access_mode;
  return {
    names: [...(isModeWaiting ? [ACCESS_MODE] : []), ...fields.map((field) => field.name)],
    labels: [
      ...(isModeWaiting ? [t("field-access-mode")] : []),
      ...fields.map((field) => field.label),
    ],
    proxy: fields.find((field) => field.name === TRUSTED_PROXY),
    isRisky: isModeWaiting || fields.some((field) => field.name === RISKY),
  };
}

/** The sections of Settings with something typed that a restart would not apply. */
function useUnsavedSections(): SettingGroup[] {
  const view = useQuery({ queryKey: keys.settingValues, queryFn: api.settingValues });
  const { drafts } = useDrafts();
  const settings = view.data?.settings ?? [];
  const groups = [...new Set(settings.map((field) => field.group))];
  return groups.filter((group) => isGroupEdited(group, settings, drafts));
}

/** How a restart ended, when nobody was looking at its dialog. */
function EndNotice({
  isBack,
  onShow,
  onDismiss,
}: {
  isBack: boolean;
  onShow: () => void;
  onDismiss: () => void;
}) {
  const { t } = useI18n();
  const Icon = isBack ? CircleCheck : TriangleAlert;
  return (
    <section
      aria-label={t("restart-title")}
      className={cx(
        "reveal-in flex flex-wrap items-center gap-4 rounded-lg border bg-surface px-6 py-4",
        isBack ? "border-success" : "border-warning",
      )}
    >
      <Icon
        size={18}
        className={cx("shrink-0", isBack ? "text-success" : "text-warning")}
        aria-hidden
      />
      <p role="status" className="min-w-0 flex-1 font-semibold">
        {t(isBack ? "restart-done" : "restart-ended-badly")}
      </p>
      <Button variant="ghost" onClick={onDismiss}>
        {t("action-close")}
      </Button>
      <Button onClick={onShow}>{t("action-show")}</Button>
    </section>
  );
}

function Banner({ isRestarting, onOpen }: { isRestarting: boolean; onOpen: () => void }) {
  const { t, locale } = useI18n();
  const { labels } = useWaiting();
  return (
    <section
      aria-label={t("restart-title")}
      className="flex flex-wrap items-center gap-4 rounded-lg border border-info bg-surface px-6 py-4"
    >
      {isRestarting ? (
        <LoaderCircle size={18} className="shrink-0 animate-spin text-info" aria-hidden />
      ) : (
        <Clock size={18} className="shrink-0 text-info" aria-hidden />
      )}
      <div className="flex min-w-0 flex-1 flex-col gap-1">
        <p className="font-semibold">{t(isRestarting ? "restart-under-way" : "restart-needed")}</p>
        {!isRestarting && labels.length > 0 && (
          <p className="text-fg-muted">
            {new Intl.ListFormat(locale, { type: "conjunction" }).format(labels)}
          </p>
        )}
      </div>
      <Button icon={isRestarting ? undefined : RotateCw} onClick={onOpen}>
        {t(isRestarting ? "action-show" : "action-restart")}
      </Button>
    </section>
  );
}

type RestartDialogProps = {
  run: DepotRun;
  restart: ReturnType<typeof useMutation<void, Error, Order>>;
  waitingImports: number;
  onClose: () => void;
};

function RestartDialog({ run, restart, waitingImports, onClose }: RestartDialogProps) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const { isRisky, names, proxy } = useWaiting();
  const unsaved = useUnsavedSections();
  const failure = restart.error instanceof RestartFailure ? restart.error : null;
  const isBusy = run.active_downloads + run.active_uploads + run.active_imports > 0;
  const before = restart.variables?.before ?? run;
  const isConfirming = !restart.isPending && !restart.isSuccess && !failure;

  let footer: ReactNode;
  if (isConfirming) {
    footer = (
      <>
        <Button variant="ghost" onClick={onClose}>
          {t("action-cancel")}
        </Button>
        <Button
          variant="accent"
          icon={RotateCw}
          data-autofocus
          onClick={() => restart.mutate({ before: run, evenIfBusy: isBusy, isAsked: false })}
        >
          {t(isBusy ? "action-restart-anyway" : "action-restart")}
        </Button>
      </>
    );
  } else if (failure) {
    footer = (
      <>
        <Button variant="ghost" onClick={onClose}>
          {t("action-close")}
        </Button>
        <Button
          icon={RotateCw}
          onClick={() => restart.mutate({ before, evenIfBusy: false, isAsked: true })}
        >
          {t("action-keep-waiting")}
        </Button>
      </>
    );
  } else if (restart.isSuccess) {
    footer = <Button onClick={onClose}>{t("action-done")}</Button>;
  }

  return (
    <Dialog
      isOpen
      title={t("restart-title")}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={footer}
    >
      <div className="flex flex-col gap-4">
        {isConfirming && (
          <>
            <p>{t("restart-description")}</p>
            {isBusy && <Interrupted run={run} />}
            {unsaved.length > 0 && <Unsaved sections={unsaved} onNavigate={onClose} />}
            {proxy && <ProxyWarning field={proxy} />}
            {isRisky && (
              <p className="flex items-start gap-2 text-fg-muted">
                <Info size={16} className="mt-0.5 shrink-0 text-info" aria-hidden />
                {t("restart-confirm-after", { minutes: CONFIRM_MINUTES })}
              </p>
            )}
            {restart.isError && (
              <p role="alert" className="reveal-in text-danger">
                {restart.error instanceof ApiError && restart.error.code === "conflict"
                  ? t("restart-became-busy")
                  : errorMessage(restart.error)}
              </p>
            )}
          </>
        )}
        {restart.isPending && (
          <div role="status" className="fade-in flex flex-col gap-3 py-2">
            <p>
              {waitingImports > 0
                ? t("restart-waits-imports", { count: waitingImports })
                : t("restart-waiting")}
            </p>
            <Progress label={t("restart-under-way")} />
            <p className="text-fg-muted">{t("restart-waiting-help")}</p>
          </div>
        )}
        {failure && <Advice reason={failure.reason} isRisky={isRisky} names={names} />}
        {restart.isSuccess && <Back onNavigate={onClose} />}
      </div>
    </Dialog>
  );
}

/** What was typed and not saved is not part of the restart. */
function Unsaved({ sections, onNavigate }: { sections: SettingGroup[]; onNavigate: () => void }) {
  const { t } = useI18n();
  return (
    <div className="flex items-start gap-2 rounded-md border border-warning p-3">
      <PencilLine size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
      <div className="flex flex-col gap-1">
        <p>{t("restart-unsaved")}</p>
        <ul className="flex flex-wrap gap-x-4 gap-y-1">
          {sections.map((section) => (
            <li key={section}>
              <Link
                to={`/settings/${section}`}
                onClick={onNavigate}
                className="rounded-sm text-accent hover:underline"
              >
                {t(`settings-section-${section}`)}
              </Link>
            </li>
          ))}
        </ul>
      </div>
    </div>
  );
}

function Interrupted({ run }: { run: DepotRun }) {
  const { t } = useI18n();
  const items = [
    { id: "restart-stops-downloads", count: run.active_downloads },
    { id: "restart-stops-uploads", count: run.active_uploads },
    { id: "restart-stops-imports", count: run.active_imports },
  ].filter(({ count }) => count > 0);
  return (
    <div className="flex items-start gap-2 rounded-md border border-warning p-3">
      <TriangleAlert size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
      <ul className="flex flex-col gap-1">
        {items.map(({ id, count }) => (
          <li key={id}>{t(id, { count })}</li>
        ))}
      </ul>
    </div>
  );
}

function Advice({
  reason,
  isRisky,
  names,
}: {
  reason: "late" | "shut_out";
  isRisky: boolean;
  /** The settings this restart was to apply. */
  names: string[];
}) {
  const { t } = useI18n();
  const minutes = CONFIRM_MINUTES;
  const steps =
    reason === "shut_out"
      ? [t("restart-advice-other-address"), t("restart-advice-undone", { minutes })]
      : [
          ...(isRisky
            ? [t("restart-advice-other-address"), t("restart-advice-undone", { minutes })]
            : []),
          t("restart-advice-reload"),
          t("restart-advice-running"),
        ];
  const reset = `patina-depot settings reset${names[0] ? ` ${names[0]}` : ""}`;
  return (
    <div role="alert" className="fade-in flex flex-col gap-3">
      <p className="flex items-start gap-2">
        <TriangleAlert size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
        {t(reason === "shut_out" ? "restart-shut-out" : "restart-late")}
      </p>
      <ul className="flex list-disc flex-col gap-2 pl-6 text-fg-muted">
        {steps.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </ul>
      {reason === "late" && (
        <>
          <Command label={t("restart-advice-log")} command="docker compose logs --tail 50 depot" />
          <div className="flex flex-col gap-1">
            <p>{t("restart-advice-reset")}</p>
            {names.length > 1 && (
              <p className="text-fg-muted">
                {t("restart-advice-reset-names", { names: names.join(", ") })}
              </p>
            )}
            <p className="text-fg-muted">{t("restart-advice-reset-all")}</p>
          </div>
          <Command
            label={t("owner-with-docker")}
            command={`docker compose exec depot ${reset}\ndocker compose restart depot`}
          />
          <Command
            label={t("owner-without-docker")}
            help={t("restart-advice-reset-native")}
            command={reset}
          />
        </>
      )}
    </div>
  );
}

/** It is back; says so if it had to leave a saved value out. */
function Back({ onNavigate }: { onNavigate: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const report = useQuery({ queryKey: keys.diagnostics, queryFn: api.diagnostics });
  const start = report.data?.checks.filter(
    (check) => check.area === "start" && check.state !== "ok",
  );
  return (
    <div role="status" className="fade-in flex flex-col gap-4">
      <p className="icon-land flex items-start gap-2">
        <CircleCheck size={16} className="mt-0.5 shrink-0 text-success" aria-hidden />
        {t("restart-done")}
      </p>
      {report.isPending && <p className="text-fg-muted">{t("restart-checking")}</p>}
      {report.isError && <p className="text-danger">{errorMessage(report.error)}</p>}
      {start?.map((check) => (
        <div
          key={check.id}
          className="reveal-in flex items-start gap-2 rounded-md border border-warning p-3"
        >
          <TriangleAlert size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
          <div className="flex flex-col gap-1">
            <p>{check.summary}</p>
            {check.fix && <p className="text-fg-muted">{check.fix}</p>}
          </div>
        </div>
      ))}
      {report.data?.state === "ok" && <p className="text-fg-muted">{t("restart-all-well")}</p>}
      {report.data && report.data.state !== "ok" && (
        <Link
          to="/diagnostics"
          onClick={onNavigate}
          className="self-start rounded-sm text-accent hover:underline"
        >
          {t("restart-look")}
        </Link>
      )}
    </div>
  );
}
