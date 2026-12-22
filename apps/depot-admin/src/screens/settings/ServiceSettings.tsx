import type { ServiceTestResult } from "@patina/bindings/ServiceTestResult";
import type { SettingChange } from "@patina/bindings/SettingChange";
import type { SettingField } from "@patina/bindings/SettingField";
import type { SettingService } from "@patina/bindings/SettingService";
import type { SettingServiceInfo } from "@patina/bindings/SettingServiceInfo";
import type { SettingsView } from "@patina/bindings/SettingsView";
import type { TestOutcome } from "@patina/bindings/TestOutcome";
import { Badge, Button, cx } from "@patina/ui";
import { useMutation } from "@tanstack/react-query";
import {
  ChevronDown,
  CircleAlert,
  CircleCheck,
  CircleDashed,
  CircleHelp,
  CircleX,
  ExternalLink,
  type LucideIcon,
  Plug,
  Unplug,
} from "lucide-react";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { useLocation } from "react-router";
import { useI18n } from "../../i18n/I18n";
import { ApiError, api } from "../../lib/api";
import { useErrorMessage } from "../../lib/queries";
import { changesOf, useDrafts } from "./drafts";
import { Rows } from "./Row";
import { SettingRow } from "./SettingRow";

/** Reached at an address, so their help is about setting them up, not about a key. */
const OWN_SERVICES: SettingService[] = ["prowlarr", "torznab", "flaresolverr", "qbittorrent"];

const OUTCOMES: Record<TestOutcome, { icon: LucideIcon; className: string }> = {
  works: { icon: CircleCheck, className: "text-success" },
  refused: { icon: CircleX, className: "text-danger" },
  unreachable: { icon: Unplug, className: "text-warning" },
  not_configured: { icon: CircleHelp, className: "text-info" },
  unexpected: { icon: CircleAlert, className: "text-warning" },
};

const fieldsOf = (view: SettingsView, service: SettingService) =>
  view.settings.filter((field) => field.service === service);

/** Services in one card, one row each, opened to edit. */
export function ServiceList({
  view,
  services,
}: {
  view: SettingsView;
  services: SettingServiceInfo[];
}) {
  return (
    <ul className="flex flex-col divide-y divide-border rounded-lg border border-border bg-surface">
      {services.map((info) => (
        <ServiceItem key={info.service} info={info} fields={fieldsOf(view, info.service)} />
      ))}
    </ul>
  );
}

function ServiceItem({ info, fields }: { info: SettingServiceInfo; fields: SettingField[] }) {
  const { t } = useI18n();
  const { drafts, problems } = useDrafts();
  // Diagnostics links here with the service as the address's hash.
  const isTarget = useLocation().hash === `#${info.service}`;
  const itemRef = useRef<HTMLLIElement>(null);
  const panelId = useId();
  const hasProblem = fields.some((field) => field.name in problems);
  const [isOpen, setIsOpen] = useState(isTarget || hasProblem);
  // A refused save opens the service it is about. It then stays open: typing
  // clears the problem, and must not close the field being typed in.
  const [hadProblem, setHadProblem] = useState(hasProblem);
  if (hasProblem !== hadProblem) {
    setHadProblem(hasProblem);
    if (hasProblem) setIsOpen(true);
  }
  const isEdited = changesOf(fields, drafts).length > 0;

  useEffect(() => {
    if (!isTarget) return;
    setIsOpen(true);
    itemRef.current?.scrollIntoView({ block: "start" });
  }, [isTarget]);

  return (
    <li ref={itemRef} className="scroll-mt-8">
      <h3>
        <button
          type="button"
          aria-expanded={isOpen}
          aria-controls={isOpen ? panelId : undefined}
          onClick={() => setIsOpen(!isOpen)}
          className="flex w-full items-center gap-4 rounded-lg px-6 py-4 text-left outline-none transition-colors duration-(--duration-fast) ease-standard hover:bg-surface-raised focus-visible:ring-2 focus-visible:ring-accent focus-visible:ring-inset"
        >
          <span className="flex min-w-0 flex-1 flex-col gap-1">
            <span className="font-semibold">{info.name}</span>
            <span className="font-normal text-fg-muted">{info.purpose}</span>
          </span>
          {isEdited && <Badge tone="accent">{t("setting-not-saved")}</Badge>}
          <ServiceState info={info} fields={fields} />
          <ChevronDown
            size={18}
            aria-hidden
            className={cx(
              "shrink-0 text-fg-subtle transition-transform duration-(--duration-base) ease-standard",
              isOpen && "rotate-180",
            )}
          />
        </button>
      </h3>
      {isOpen && (
        <div id={panelId} className="reveal-in px-6 pt-2 pb-6">
          <ServiceBody info={info} fields={fields} />
        </div>
      )}
    </li>
  );
}

export function ServiceState({
  info,
  fields,
}: {
  info: SettingServiceInfo;
  fields: SettingField[];
}) {
  const { t } = useI18n();
  if (info.is_configured) {
    return (
      <Badge tone="success" icon={CircleCheck}>
        {t("service-set-up")}
      </Badge>
    );
  }
  return fields.some((field) => field.is_set || field.is_unreadable) ? (
    <Badge tone="warning" icon={CircleAlert}>
      {t("service-incomplete")}
    </Badge>
  ) : (
    <Badge icon={CircleDashed}>{t("service-not-set-up")}</Badge>
  );
}

/** How to get the key, the fields and the test. */
export function ServiceBody({
  info,
  fields,
}: {
  info: SettingServiceInfo;
  fields: SettingField[];
}) {
  const { t } = useI18n();
  const isOwn = OWN_SERVICES.includes(info.service);
  const host = new URL(info.url).hostname.replace(/^www\./, "");
  return (
    <div className="flex flex-col gap-6">
      <HowTo
        title={t(isOwn ? "service-how-to-set-up" : "service-how-to-key")}
        isDone={info.is_configured}
        link={{ url: info.url, label: t("service-open-page", { host }) }}
      >
        {info.steps.map((step) => (
          <li key={step}>{step}</li>
        ))}
      </HowTo>
      <Rows>
        {fields.map((field) => (
          <SettingRow key={field.name} field={field} />
        ))}
      </Rows>
      <ServiceTest info={info} fields={fields} />
    </div>
  );
}

/** Numbered steps and the official page they talk about; open until they are done. */
export function HowTo({
  title,
  isDone,
  link,
  children,
}: {
  title: string;
  isDone: boolean;
  link?: { url: string; label: string };
  /** The steps, as list items. */
  children: ReactNode;
}) {
  return (
    <details open={!isDone} className="group rounded-md border border-border bg-canvas px-4 py-3">
      <summary className="flex cursor-pointer list-none items-center gap-2 rounded-sm font-semibold outline-none focus-visible:ring-2 focus-visible:ring-accent">
        <CircleHelp size={16} className="text-fg-subtle" aria-hidden />
        <span className="flex-1">{title}</span>
        <ChevronDown
          size={16}
          aria-hidden
          className="text-fg-subtle transition-transform duration-(--duration-base) ease-standard group-open:rotate-180"
        />
      </summary>
      <ol className="mt-3 flex list-decimal flex-col gap-2 pl-6 text-fg-muted marker:text-fg-subtle">
        {children}
      </ol>
      {link && (
        <a
          href={link.url}
          target="_blank"
          rel="noreferrer"
          className="mt-3 inline-flex items-center gap-2 rounded-sm text-accent hover:underline"
        >
          <ExternalLink size={16} aria-hidden />
          {link.label}
        </a>
      )}
    </details>
  );
}

function ServiceTest({ info, fields }: { info: SettingServiceInfo; fields: SettingField[] }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const { drafts, setProblems } = useDrafts();
  const changes = changesOf(fields, drafts);
  const test = useMutation({
    mutationFn: (values: SettingChange[]) => api.testService(info.service, values),
    onSuccess: () => setProblems([]),
    onError: (error) => {
      if (error instanceof ApiError) setProblems(error.problems);
    },
    // Typed keys are not kept once the page is left.
    gcTime: 0,
  });
  // An answer is about what was typed then: it goes as soon as that changes.
  const isCurrent = JSON.stringify(test.variables) === JSON.stringify(changes);
  const hasProblems = test.error instanceof ApiError && test.error.problems.length > 0;
  return (
    <div className="flex flex-wrap items-center gap-x-4 gap-y-2">
      <Button icon={Plug} isLoading={test.isPending} onClick={() => test.mutate(changes)}>
        {t("action-test", { service: info.name })}
      </Button>
      <div role="status" className="min-w-0 flex-1 basis-64">
        {test.isPending && <span className="fade-in text-fg-muted">{t("service-testing")}</span>}
        {isCurrent && test.isSuccess && <TestResult result={test.data} />}
        {isCurrent && test.isError && (
          <span className="reveal-in flex items-start gap-2 text-danger">
            <CircleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
            {hasProblems ? t("service-test-fields") : errorMessage(test.error)}
          </span>
        )}
        {!test.isPending && !(isCurrent && !test.isIdle) && changes.length > 0 && (
          <span className="text-fg-muted">{t("service-test-typed")}</span>
        )}
      </div>
    </div>
  );
}

function TestResult({ result }: { result: ServiceTestResult }) {
  const { t } = useI18n();
  const { icon: Icon, className } = OUTCOMES[result.outcome];
  return (
    <span className="reveal-in icon-land flex items-start gap-2">
      <Icon size={16} className={cx("mt-0.5 shrink-0", className)} aria-hidden />
      <span>
        {result.message}
        {result.version && (
          <span className="text-fg-muted">
            {" "}
            {t("service-version", { version: result.version })}
          </span>
        )}
      </span>
    </span>
  );
}
