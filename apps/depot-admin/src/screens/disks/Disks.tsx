import type { DiskItem } from "@patina/bindings/DiskItem";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { Button, cx, EmptyState, ErrorState, Skeleton } from "@patina/ui";
import { useQuery } from "@tanstack/react-query";
import {
  Bell,
  ChevronDown,
  FolderPlus,
  HardDriveDownload,
  type LucideIcon,
  Pause,
  ShieldCheck,
  TriangleAlert,
  WandSparkles,
} from "lucide-react";
import { type ReactNode, useEffect, useId, useState } from "react";
import { Link, useLocation } from "react-router";
import { useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { keys, useErrorMessage } from "../../lib/queries";
import { IgdbHint, useMetadata } from "../GameMetadata";
import { AddDisk } from "./AddDisk";
import { AnswerDialog } from "./AnswerDialog";
import { AnsweringContext, type Outcome } from "./answering";
import { BulkOutcome } from "./BulkOutcome";
import { DiskCard } from "./DiskCard";
import { DiskHistory } from "./DiskHistory";
import { DiskStart } from "./DiskStart";
import { useDisks } from "./disk";
import { Failures } from "./Failures";
import { Duplicates, LeftAlone } from "./LeftAlone";
import { canAskToNotify, useNotifyPermission } from "./notices";
import { Questions } from "./Questions";

const total = (disks: ImportDisk[], key: "to_answer" | "failed" | "duplicates" | "left_alone") =>
  disks.reduce((sum, disk) => sum + disk.counts[key], 0);

/** Folders of the owner's shares that the Depot empties into the library by itself. */
export function Disks() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const query = useDisks();
  const metadata = useMetadata();
  const [outcome, setOutcome] = useState<Outcome | null>(null);
  const [asking, setAsking] = useState<{ disk: ImportDisk; item: DiskItem } | null>(null);
  const [isAdding, setIsAdding] = useState(false);
  const data = query.data;
  const disks = data?.disks ?? [];
  const { hash } = useLocation();
  const isLoaded = data !== undefined;
  // The router does not go to the part of the page a link names.
  useEffect(() => {
    if (isLoaded && hash) document.getElementById(hash.slice(1))?.scrollIntoView();
  }, [isLoaded, hash]);
  // The history outlives a forgotten disk, and so does its Undo.
  const past = useQuery({
    queryKey: [...keys.diskHistory, "past"],
    queryFn: () => api.diskHistory("", "", null),
    enabled: isLoaded && disks.length === 0,
  });
  const hasPast = (past.data?.moves.length ?? 0) > 0;
  const canAdd = data?.has_shares === true && data.has_import_folder;
  const add = (
    <Button variant="accent" icon={FolderPlus} onClick={() => setIsAdding(true)}>
      {t("action-add-disk")}
    </Button>
  );
  return (
    <AnsweringContext
      value={{ ask: (disk, item) => setAsking({ disk, item }), report: setOutcome }}
    >
      <header className="flex flex-wrap items-start justify-between gap-4">
        <div className="min-w-0 max-w-3xl flex-1 basis-72">
          <h1 className="text-2xl font-semibold">{t("nav-disks")}</h1>
          <p className="text-fg-muted">{t("disks-description")}</p>
        </div>
        <div className="flex flex-wrap gap-3">
          {disks.length > 0 && <NotifyButton />}
          {canAdd && disks.length > 0 && add}
        </div>
      </header>
      {query.isPending && (
        <div className="flex flex-col gap-4" aria-busy>
          <Skeleton className="h-48" />
          <Skeleton className="h-64" />
        </div>
      )}
      {query.isError && !data && (
        <ErrorState
          title={t("disks-error")}
          message={errorMessage(query.error)}
          action={<Button onClick={() => void query.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {query.isError && data && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(query.error)}
        </p>
      )}
      {data && !data.has_shares && <DiskStart />}
      {data?.has_shares && !data.has_import_folder && (
        <p className="flex items-start gap-2 rounded-lg border border-warning bg-surface p-4">
          <TriangleAlert size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
          <span>
            {t("disk-start-imports-off")}{" "}
            <Link to="/settings/imports" className="rounded-sm text-accent hover:underline">
              {t("imports-choose-folder")}
            </Link>
          </span>
        </p>
      )}
      {canAdd && disks.length === 0 && (
        <EmptyState
          icon={HardDriveDownload}
          className="rounded-lg border border-border bg-surface"
          title={t("disks-empty")}
          description={t("disks-empty-help")}
          action={add}
        />
      )}
      {disks.length > 0 && (
        <ul className={cx("fade-in grid gap-4", disks.length > 2 && "xl:grid-cols-2")}>
          {disks.map((disk) => (
            <li key={disk.name} className="min-w-0">
              <DiskCard disk={disk} />
            </li>
          ))}
        </ul>
      )}
      {data && data.leftovers.length > 0 && <Leftovers folders={data.leftovers} />}
      {data && <Promises />}
      {data && (disks.length > 0 || hasPast) && (
        <>
          {outcome && <BulkOutcome outcome={outcome} onClose={() => setOutcome(null)} />}
          {total(disks, "to_answer") > 0 && (
            <Section
              id="disk-questions"
              title={t("disk-questions-title", { count: total(disks, "to_answer") })}
              help={t("disk-questions-help")}
            >
              {metadata.data && <IgdbHint status={metadata.data} />}
              <PerDisk disks={disks} count={(disk) => disk.counts.to_answer}>
                {(disk) => <Questions disk={disk} platforms={data.platforms} />}
              </PerDisk>
            </Section>
          )}
          {total(disks, "failed") > 0 && (
            <Section
              id="disk-failures"
              title={t("disk-failures-title", { count: total(disks, "failed") })}
              help={t("disk-failures-help")}
            >
              <PerDisk disks={disks} count={(disk) => disk.counts.failed}>
                {(disk) => <Failures disk={disk} />}
              </PerDisk>
            </Section>
          )}
          {total(disks, "duplicates") > 0 && (
            <Section
              id="disk-duplicates"
              title={t("disk-duplicates-title", { count: total(disks, "duplicates") })}
              help={t("disk-duplicates-help")}
              isFolded
            >
              <PerDisk disks={disks} count={(disk) => disk.counts.duplicates}>
                {(disk) => <Duplicates disk={disk} platforms={data.platforms} />}
              </PerDisk>
            </Section>
          )}
          {total(disks, "left_alone") > 0 && (
            <Section
              id="disk-left-alone"
              title={t("disk-left-alone-title", { count: total(disks, "left_alone") })}
              help={t("disk-left-alone-help")}
              isFolded
            >
              <PerDisk disks={disks} count={(disk) => disk.counts.left_alone}>
                {(disk) => <LeftAlone disk={disk} />}
              </PerDisk>
            </Section>
          )}
          <Section id="disk-history" title={t("disk-history-title")} help={t("disk-history-help")}>
            <DiskHistory disks={disks} />
          </Section>
        </>
      )}
      {isAdding && <AddDisk onClose={() => setIsAdding(false)} />}
      {asking && data && (
        <AnswerDialog
          key={asking.item.id}
          disk={asking.disk}
          item={asking.item}
          platforms={data.platforms}
          onClose={() => setAsking(null)}
        />
      )}
    </AnsweringContext>
  );
}

/** Hidden folders of moves the Depot knows nothing of any more. Only the owner can tell. */
function Leftovers({ folders }: { folders: string[] }) {
  const { t } = useI18n();
  return (
    <section
      aria-labelledby="disk-leftovers"
      className="flex flex-col gap-2 rounded-lg border border-warning bg-surface p-4"
    >
      <h2 id="disk-leftovers" className="flex items-center gap-2 font-semibold">
        <TriangleAlert size={16} className="shrink-0 text-warning" aria-hidden />
        {t("disk-leftovers", { count: folders.length })}
      </h2>
      <p className="text-fg-muted">{t("disk-leftovers-help")}</p>
      <ul className="break-all font-mono text-xs">
        {folders.map((folder) => (
          <li key={folder}>{folder}</li>
        ))}
      </ul>
    </section>
  );
}

/** Nobody checks before a game moves, so the page says what it will and will not do. */
function Promises() {
  const { t } = useI18n();
  const promises: { icon: LucideIcon; text: string }[] = [
    { icon: WandSparkles, text: t("disks-promise-automatic") },
    { icon: ShieldCheck, text: t("disks-promise-checked") },
    { icon: ShieldCheck, text: t("disks-promise-saves") },
    { icon: Pause, text: t("disks-promise-pause") },
  ];
  return (
    <ul
      aria-label={t("disks-promises")}
      className="grid gap-x-6 gap-y-3 text-fg-muted sm:grid-cols-2"
    >
      {promises.map(({ icon: Icon, text }) => (
        <li key={text} className="flex items-start gap-2">
          <Icon size={16} className="mt-0.5 shrink-0" aria-hidden />
          {text}
        </li>
      ))}
    </ul>
  );
}

function NotifyButton() {
  const { t } = useI18n();
  const { permission, ask } = useNotifyPermission();
  if (!canAskToNotify(permission)) return null;
  return (
    <Button variant="ghost" icon={Bell} onClick={ask}>
      {t("action-notify-disk")}
    </Button>
  );
}

function Section({
  id,
  title,
  help,
  isFolded = false,
  children,
}: {
  id: string;
  title: string;
  help: string;
  /** Closed until asked for. Its lists are only loaded then. */
  isFolded?: boolean;
  children: ReactNode;
}) {
  const [isOpen, setIsOpen] = useState(!isFolded);
  const { hash, key } = useLocation();
  // biome-ignore lint/correctness/useExhaustiveDependencies: the same link pressed again opens it again
  useEffect(() => {
    if (hash === `#${id}`) setIsOpen(true);
  }, [hash, id, key]);
  const bodyId = useId();
  return (
    <section
      id={id}
      aria-labelledby={`${id}-title`}
      className="flex scroll-mt-4 flex-col gap-4 rounded-lg border border-border bg-surface p-4 sm:p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id={`${id}-title`} className="font-semibold text-lg">
          {isFolded ? (
            <button
              type="button"
              aria-expanded={isOpen}
              aria-controls={bodyId}
              onClick={() => setIsOpen(!isOpen)}
              className="flex w-full items-center justify-between gap-3 rounded-sm text-left"
            >
              {title}
              <ChevronDown
                size={18}
                aria-hidden
                className={`shrink-0 text-fg-subtle transition-transform duration-(--duration-base) ease-standard ${isOpen ? "rotate-180" : ""}`}
              />
            </button>
          ) : (
            title
          )}
        </h2>
        <p className="text-fg-muted">{help}</p>
      </div>
      <div id={bodyId} hidden={!isOpen} className={isOpen ? "flex flex-col gap-4" : undefined}>
        {isOpen && children}
      </div>
    </section>
  );
}

/** The same list for each disk that has something in it, under its name when there are several. */
function PerDisk({
  disks,
  count,
  children,
}: {
  disks: ImportDisk[];
  count: (disk: ImportDisk) => number;
  children: (disk: ImportDisk) => ReactNode;
}) {
  return disks
    .filter((disk) => count(disk) > 0)
    .map((disk) => (
      <div key={disk.name} className="flex flex-col gap-3">
        {disks.length > 1 && <h3 className="break-words font-semibold">{disk.name}</h3>}
        {children(disk)}
      </div>
    ));
}
