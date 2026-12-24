import type { AdminGame } from "@patina/bindings/AdminGame";
import type { ContentItem } from "@patina/bindings/ContentItem";
import type { ContentPart } from "@patina/bindings/ContentPart";
import type { GameContents } from "@patina/bindings/GameContents";
import type { MissingContent } from "@patina/bindings/MissingContent";
import type { ReleasedContent } from "@patina/bindings/ReleasedContent";
import { Badge, type BadgeTone, Button, Skeleton } from "@patina/ui";
import { useQuery } from "@tanstack/react-query";
import {
  ArrowUpCircle,
  CircleCheck,
  Globe,
  History,
  Info,
  LoaderCircle,
  type LucideIcon,
  Network,
  PackagePlus,
} from "lucide-react";
import type { ReactNode } from "react";
import { type Locale, useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatBytes, formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const PARTS: ContentPart[] = ["base", "update", "dlc", "licence", "other"];
/** Switch versions count in steps of this: v131072 is the second update. */
const VERSION_STEP = 65_536;
const CHECKING_REFRESH_MS = 10_000;

function formatDay(date: string, locale: Locale): string {
  const parsed = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(parsed.getTime())) return date;
  return parsed.toLocaleDateString(locale, { dateStyle: "medium", timeZone: "UTC" });
}

/** The game, its updates and its DLC as they lie on the disk, and what is missing. */
export function GameFiles({ game }: { game: AdminGame }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const contents = useQuery({
    queryKey: keys.gameContents(game.id),
    queryFn: () => api.gameContents(game.id),
    refetchInterval: ({ state }) =>
      state.data?.items.some((item) => item.checked_count < item.file_count)
        ? CHECKING_REFRESH_MS
        : false,
  });
  if (contents.isPending) return <Skeleton className="h-40" />;
  if (contents.isError) {
    return (
      <div role="alert" className="flex flex-wrap items-center gap-3 text-danger">
        <span className="flex-1 basis-56">
          {t("contents-error")} {errorMessage(contents.error)}
        </span>
        <Button size="sm" onClick={() => void contents.refetch()}>
          {t("action-retry")}
        </Button>
      </div>
    );
  }
  return (
    <>
      <Comparison game={game} contents={contents.data} />
      <Items items={contents.data.items} />
    </>
  );
}

function Section({ title, children }: { title: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3">
      <h3 className="font-semibold">{title}</h3>
      {children}
    </section>
  );
}

function Line({
  icon: Icon,
  tone,
  children,
}: {
  icon: LucideIcon;
  tone: string;
  children: ReactNode;
}) {
  return (
    <div className="flex items-start gap-2">
      <Icon size={18} className={`mt-0.5 shrink-0 ${tone}`} aria-hidden />
      <div className="flex min-w-0 flex-1 flex-col gap-2">{children}</div>
    </div>
  );
}

/** Whether something newer exists, or how the game plays online. */
function Comparison({ game, contents }: { game: AdminGame; contents: GameContents }) {
  const { t, locale } = useI18n();
  if (game.platform === "pc") {
    return (
      <Section title={t("contents-online")}>
        {contents.online === "online_fix" ? (
          <Line icon={Globe} tone="text-success">
            {t("contents-online-fix")}
          </Line>
        ) : contents.online === "local_network" ? (
          <Line icon={Network} tone="text-info">
            {t("contents-online-lan")}
          </Line>
        ) : (
          <Line icon={Info} tone="text-fg-muted">
            {t("contents-online-none")}
          </Line>
        )}
      </Section>
    );
  }
  const { released } = contents;
  return (
    <Section title={t("contents-newer")}>
      {released ? (
        <>
          <Released released={released} items={contents.items} />
          <p className="text-fg-subtle text-sm">
            {t("contents-checked", { date: formatDate(released.checked_at, locale) })}
          </p>
        </>
      ) : (
        <Line icon={Info} tone="text-fg-muted">
          {t(
            game.platform !== "switch"
              ? "contents-no-list"
              : contents.can_compare
                ? "contents-not-listed"
                : "contents-list-pending",
          )}
        </Line>
      )}
    </Section>
  );
}

function Released({ released, items }: { released: ReleasedContent; items: ContentItem[] }) {
  const { t, locale } = useI18n();
  const { missing_update: update, missing_dlc: dlc } = released;
  const outdated = items.filter(
    (item) => item.part !== "update" && item.is_outdated && !item.is_superseded,
  );
  const isWhole = !update && dlc.length === 0 && outdated.length === 0;
  return (
    <>
      {isWhole && (
        <Line icon={CircleCheck} tone="text-success">
          {t("contents-whole")}
        </Line>
      )}
      {update && (
        <Line icon={ArrowUpCircle} tone="text-warning">
          {update.released
            ? t("contents-missing-update-dated", {
                version: update.version ?? "",
                date: formatDay(update.released, locale),
              })
            : t("contents-missing-update", { version: update.version ?? "" })}
        </Line>
      )}
      {outdated.length > 0 && (
        <Line icon={ArrowUpCircle} tone="text-warning">
          {t("contents-outdated", { count: outdated.length })}
        </Line>
      )}
      {dlc.length > 0 && (
        <Line icon={PackagePlus} tone="text-warning">
          {t("contents-missing-dlc", { count: dlc.length })}
          <MissingList missing={dlc} />
        </Line>
      )}
      {released.unnamed_dlc > 0 && (
        <p className="text-fg-muted">
          {t("contents-unnamed-dlc", { count: released.unnamed_dlc })}
        </p>
      )}
    </>
  );
}

function MissingList({ missing }: { missing: MissingContent[] }) {
  const { locale } = useI18n();
  return (
    <ul className="flex max-h-48 flex-col divide-y divide-border overflow-y-auto rounded-md border border-border">
      {missing.map((item) => (
        <li key={item.title_id} className="flex items-baseline gap-4 px-3 py-2">
          <span className="min-w-0 flex-1 break-words">{item.name}</span>
          {item.released && (
            <span className="shrink-0 text-fg-muted text-sm tabular-nums">
              {formatDay(item.released, locale)}
            </span>
          )}
        </li>
      ))}
    </ul>
  );
}

function Items({ items }: { items: ContentItem[] }) {
  const { t } = useI18n();
  if (items.length === 0) return <p className="text-fg-muted">{t("contents-empty")}</p>;
  return (
    <Section title={t("contents-title")}>
      {PARTS.map((part) => {
        const own = items.filter((item) => item.part === part);
        if (own.length === 0) return null;
        return (
          <div key={part} className="flex flex-col gap-2">
            <h4 className="text-fg-muted">{t(`contents-part-${part}`, { count: own.length })}</h4>
            <ul className="flex flex-col divide-y divide-border rounded-md border border-border">
              {own.map((item) => (
                <Item key={item.path} item={item} />
              ))}
            </ul>
          </div>
        );
      })}
    </Section>
  );
}

function versionNumber(version: string): number | null {
  const number = Number(/^v(\d+)$/.exec(version)?.[1]);
  return Number.isInteger(number) && number > 0 && number % VERSION_STEP === 0
    ? number / VERSION_STEP
    : null;
}

function Item({ item }: { item: ContentItem }) {
  const { t, locale } = useI18n();
  const step = item.version ? versionNumber(item.version) : null;
  const facts = [
    item.version &&
      (step !== null && item.part === "update"
        ? t("contents-version-step", { version: item.version, number: step })
        : t("contents-version", { version: item.version })),
    item.released && formatDay(item.released, locale),
    item.title_id,
    item.file_count > 1 && t("contents-files", { count: item.file_count }),
    formatBytes(item.size_bytes, locale),
  ].filter(Boolean);
  const badge = itemBadge(item);
  const path = item.path || t("contents-whole-folder");
  return (
    <li className="flex flex-wrap items-center gap-x-4 gap-y-2 px-3 py-2">
      <div className="flex min-w-0 flex-1 basis-64 flex-col">
        <span className="break-words font-semibold">{item.name ?? path}</span>
        {item.name && (
          <span className="break-all font-mono text-fg-subtle text-xs">{item.path}</span>
        )}
        <span className="break-words text-fg-muted text-sm tabular-nums">{facts.join(" · ")}</span>
      </div>
      {badge && (
        <Badge icon={badge.icon} tone={badge.tone}>
          {t(badge.text)}
        </Badge>
      )}
    </li>
  );
}

function itemBadge(item: ContentItem): { icon: LucideIcon; tone: BadgeTone; text: string } | null {
  if (item.checked_count < item.file_count) {
    return { icon: LoaderCircle, tone: "info", text: "contents-checking" };
  }
  if (item.is_superseded) return { icon: History, tone: "neutral", text: "contents-superseded" };
  if (item.is_outdated) {
    return { icon: ArrowUpCircle, tone: "warning", text: "contents-item-outdated" };
  }
  return null;
}
