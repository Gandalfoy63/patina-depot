import type { AdminGame } from "@patina/bindings/AdminGame";
import type { AdminGameMetadata } from "@patina/bindings/AdminGameMetadata";
import type { GameDetails } from "@patina/bindings/GameDetails";
import type { MetadataChoice } from "@patina/bindings/MetadataChoice";
import type { MetadataMatch } from "@patina/bindings/MetadataMatch";
import type { MetadataState } from "@patina/bindings/MetadataState";
import type { MetadataStatus } from "@patina/bindings/MetadataStatus";
import type { OwnGameDetails } from "@patina/bindings/OwnGameDetails";
import {
  Badge,
  type BadgeTone,
  Button,
  Dialog,
  ErrorState,
  Field,
  Input,
  Progress,
  Skeleton,
  Tabs,
  Textarea,
} from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CircleCheck,
  CircleHelp,
  CircleOff,
  Clock,
  Gamepad2,
  Info,
  type LucideIcon,
  Pencil,
  RefreshCw,
  Search,
  TriangleAlert,
  WandSparkles,
} from "lucide-react";
import { type FormEvent, useState } from "react";
import { Link } from "react-router";
import { type Locale, useI18n } from "../i18n/I18n";
import { api, gameArtUrl } from "../lib/api";
import { formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";
import { useRefreshOn } from "./disks/disk";

const RUNNING_REFRESH_MS = 3_000;
/** Games arrive and lookups start by themselves. */
const IDLE_REFRESH_MS = 30_000;

const STATES: Record<MetadataState, { icon: LucideIcon; tone: BadgeTone }> = {
  waiting: { icon: Clock, tone: "info" },
  recognised: { icon: CircleCheck, tone: "success" },
  unrecognised: { icon: CircleHelp, tone: "warning" },
  failed: { icon: TriangleAlert, tone: "warning" },
};

/** Nothing goes on by itself before that. */
const isPaused = ({ paused_until }: MetadataStatus) =>
  paused_until !== null && paused_until * 1000 > Date.now();

function refreshInterval(status: MetadataStatus | undefined): number {
  if (!status) return IDLE_REFRESH_MS;
  const isBusy = status.is_running || status.is_requested;
  const waiting = status.games - status.described - status.unrecognised - status.failed;
  const isNext = waiting > 0 && !isPaused(status);
  return isBusy || isNext ? RUNNING_REFRESH_MS : IDLE_REFRESH_MS;
}

export function useMetadata() {
  const query = useQuery({
    queryKey: keys.metadata,
    queryFn: api.metadata,
    refetchInterval: ({ state }) => refreshInterval(state.data),
  });
  const { data } = query;
  // Covers and new games belong to the list of games, which has no news of its own.
  useRefreshOn(
    data ? [data.games, data.described, data.with_pictures, data.is_running].join("/") : "",
    keys.games,
  );
  return query;
}

/** How much of the library is described, and a way to look again. */
export function MetadataPanel() {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const status = useMetadata();
  const scan = useMutation({
    mutationFn: api.scanMetadata,
    onSuccess: () => client.invalidateQueries({ queryKey: keys.metadata }),
  });
  if (status.isPending) return <Skeleton className="h-32" />;
  if (status.isError) {
    return (
      <div
        role="alert"
        className="flex flex-wrap items-center gap-3 rounded-lg border border-border bg-surface p-4 text-danger"
      >
        <span className="flex-1 basis-56">
          {t("metadata-error")} {errorMessage(status.error)}
        </span>
        <Button size="sm" onClick={() => void status.refetch()}>
          {t("action-retry")}
        </Button>
      </div>
    );
  }
  const {
    games,
    described,
    with_pictures,
    unrecognised,
    failed,
    is_running,
    finished_at,
    looked_up,
    to_look_up,
    paused_until,
  } = status.data;
  const isStarting = status.data.is_requested && !is_running;
  if (games === 0) return null;
  return (
    <section
      aria-labelledby="metadata-title"
      className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-4 sm:p-6"
    >
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-1 basis-64 flex-col gap-1">
          <h2 id="metadata-title" className="font-semibold text-lg">
            {t("metadata-title")}
          </h2>
          <p className="text-fg-muted">{t("metadata-help")}</p>
        </div>
        <div className="flex flex-wrap gap-2">
          <Button
            icon={Search}
            isLoading={is_running || isStarting || scan.isPending}
            onClick={() => scan.mutate(false)}
          >
            {t(
              is_running
                ? "metadata-running"
                : isStarting
                  ? "metadata-starting"
                  : "action-scan-metadata",
            )}
          </Button>
          {!is_running && !isStarting && (
            <Button
              variant="ghost"
              icon={RefreshCw}
              disabled={scan.isPending}
              onClick={() => scan.mutate(true)}
            >
              {t("action-scan-metadata-whole")}
            </Button>
          )}
        </div>
      </div>
      <ul className="flex flex-wrap gap-x-8 gap-y-2 tabular-nums">
        <li>{t("metadata-described", { count: described, total: games })}</li>
        <li>{t("metadata-pictures", { count: with_pictures, total: games })}</li>
        <li>
          {unrecognised > 0 ? (
            <Link
              to="/games?status=unrecognised"
              className="flex items-center gap-2 rounded-sm text-accent hover:underline"
            >
              <CircleHelp size={16} className="text-warning" aria-hidden />
              {t("metadata-unrecognised", { count: unrecognised })}
            </Link>
          ) : (
            t("metadata-unrecognised", { count: 0 })
          )}
        </li>
      </ul>
      {(unrecognised > 0 || status.data.refused.length > 0) && <IgdbHint status={status.data} />}
      {is_running && (
        <div className="flex flex-col gap-2">
          <Progress
            label={t("metadata-running")}
            value={to_look_up > 0 ? looked_up / to_look_up : undefined}
          />
          <p className="text-fg-muted tabular-nums">
            {t("metadata-progress", { done: looked_up, total: to_look_up })}
          </p>
        </div>
      )}
      {!is_running && !isStarting && paused_until !== null && isPaused(status.data) && (
        <p role="status" className="text-fg-muted">
          {t("metadata-paused", { date: formatDate(paused_until, locale) })}
        </p>
      )}
      {failed > 0 && <p className="text-fg-muted">{t("metadata-failed", { count: failed })}</p>}
      {!is_running && finished_at !== null && (
        <p className="text-fg-subtle">
          {t("metadata-finished", { date: formatDate(finished_at, locale) })}
        </p>
      )}
      {scan.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(scan.error)}
        </p>
      )}
    </section>
  );
}

/** Why games are not known, and the way out: a key that is missing or refused. */
export function IgdbHint({ status }: { status: MetadataStatus }) {
  const { t } = useI18n();
  const hints = status.refused.map((service) => ({
    isRefused: true,
    text: t("metadata-key-refused", { service: t(`metadata-service-name-${service}`) }),
    action: t("action-correct-key"),
  }));
  if (!status.has_igdb) {
    hints.push({
      isRefused: false,
      text: t("metadata-needs-igdb"),
      action: t("action-add-igdb-key"),
    });
  }
  return hints.map(({ isRefused, text, action }) => (
    <p key={text} className="flex items-start gap-2 text-fg-muted">
      {isRefused ? (
        <TriangleAlert size={16} className="mt-0.5 shrink-0 text-warning" aria-hidden />
      ) : (
        <Info size={16} className="mt-0.5 shrink-0 text-info" aria-hidden />
      )}
      <span>
        {text}{" "}
        <Link to="/settings/metadata" className="rounded-sm text-accent hover:underline">
          {action}
        </Link>
      </span>
    </p>
  ));
}

function inLocale<T>(text: { en: T; fr: T }, locale: Locale, isEmpty: (value: T) => boolean): T {
  const other = locale === "en" ? "fr" : "en";
  return isEmpty(text[locale]) ? text[other] : text[locale];
}

function useGameMetadata(gameId: string) {
  return useQuery({
    queryKey: keys.gameMetadata(gameId),
    queryFn: () => api.gameMetadata(gameId),
    refetchInterval: (query) =>
      query.state.data?.state === "waiting" ? RUNNING_REFRESH_MS * 2 : false,
  });
}

/** The game as launchers show it: picture, description and facts. */
export function GameAbout({ game, onCorrect }: { game: AdminGame; onCorrect: () => void }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const metadata = useGameMetadata(game.id);
  const [isBroken, setIsBroken] = useState(false);
  return (
    <section aria-label={t("metadata-about")} className="flex flex-wrap gap-4">
      <span className="flex aspect-2/3 w-28 shrink-0 items-center justify-center self-start overflow-hidden rounded-md border border-border bg-surface">
        {game.art.has_cover && !isBroken ? (
          <img
            src={gameArtUrl(game, "cover")}
            alt=""
            className="size-full object-cover"
            onError={() => setIsBroken(true)}
          />
        ) : (
          <Gamepad2 size={28} className="text-fg-subtle" aria-hidden />
        )}
      </span>
      <div className="flex min-w-0 flex-1 basis-64 flex-col items-start gap-3">
        {metadata.isPending && (
          <>
            <Skeleton className="h-6 w-32" />
            <Skeleton className="h-24 w-full" />
          </>
        )}
        {metadata.isError && (
          <div role="alert" className="flex flex-wrap items-center gap-3 text-danger">
            {errorMessage(metadata.error)}
            <Button size="sm" onClick={() => void metadata.refetch()}>
              {t("action-retry")}
            </Button>
          </div>
        )}
        {metadata.data && (
          <>
            <StateBadge metadata={metadata.data} />
            <Facts details={metadata.data.shown} />
            {metadata.data.state === "failed" && metadata.data.next_try_at !== null && (
              <p className="text-fg-muted">
                {t("metadata-next-try", { date: formatDate(metadata.data.next_try_at, locale) })}
              </p>
            )}
            <Button size="sm" icon={Pencil} onClick={onCorrect}>
              {t("action-wrong-game")}
            </Button>
          </>
        )}
      </div>
    </section>
  );
}

function StateBadge({ metadata }: { metadata: AdminGameMetadata }) {
  const { t } = useI18n();
  const { icon, tone } = STATES[metadata.state];
  const isChosen = metadata.is_chosen && metadata.state === "recognised";
  return (
    <Badge icon={icon} tone={tone}>
      {t(isChosen ? "metadata-state-chosen" : `metadata-state-${metadata.state}`)}
    </Badge>
  );
}

function Facts({ details }: { details: GameDetails }) {
  const { t, locale } = useI18n();
  const description = inLocale(details.description, locale, (text) => !text);
  const genres = inLocale(details.genres, locale, (names) => names.length === 0);
  const facts = [
    { label: t("metadata-release-date"), value: releaseDate(details.release_date, locale) },
    { label: t("metadata-genres"), value: genres.join(", ") },
    { label: t("metadata-developers"), value: details.developers.join(", ") },
    { label: t("metadata-publishers"), value: details.publishers.join(", ") },
    {
      label: t("metadata-rating"),
      value: details.rating === null ? "" : `${details.rating} / 100`,
    },
    {
      label: t("metadata-age-ratings"),
      value: details.age_ratings.map(({ board, rating }) => `${board} ${rating}`).join(", "),
    },
  ].filter((fact) => fact.value);
  if (!description && facts.length === 0) {
    return <p className="text-fg-muted">{t("metadata-nothing")}</p>;
  }
  return (
    <>
      {description && (
        <p className="max-h-40 overflow-y-auto whitespace-pre-line break-words">{description}</p>
      )}
      {facts.length > 0 && (
        <dl className="grid grid-cols-[auto_minmax(0,1fr)] gap-x-4 gap-y-1">
          {facts.map(({ label, value }) => (
            <div key={label} className="contents">
              <dt className="text-fg-muted">{label}</dt>
              <dd className="break-words">{value}</dd>
            </div>
          ))}
        </dl>
      )}
    </>
  );
}

function releaseDate(date: string | null, locale: Locale): string {
  if (!date) return "";
  const parsed = new Date(`${date}T00:00:00Z`);
  if (Number.isNaN(parsed.getTime())) return date;
  return parsed.toLocaleDateString(locale, { dateStyle: "medium", timeZone: "UTC" });
}

type Tab = "match" | "edit";

/** Chooses which game this is, or describes it by hand. */
export function WrongGameDialog({ game, onClose }: { game: AdminGame; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const metadata = useGameMetadata(game.id);
  const [tab, setTab] = useState<Tab>("match");
  return (
    <Dialog
      isOpen
      size="lg"
      title={t("wrong-game-title", { title: game.title })}
      closeLabel={t("action-close")}
      onClose={onClose}
    >
      <div className="flex flex-col gap-4">
        <Tabs
          label={t("wrong-game-tabs")}
          selected={tab}
          onSelect={setTab}
          tabs={[
            { id: "match", label: t("wrong-game-tab-match") },
            { id: "edit", label: t("wrong-game-tab-edit") },
          ]}
        />
        {metadata.isPending && <Skeleton className="h-64" />}
        {metadata.isError && !metadata.data && (
          <ErrorState
            title={t("metadata-game-error")}
            message={errorMessage(metadata.error)}
            action={<Button onClick={() => void metadata.refetch()}>{t("action-retry")}</Button>}
          />
        )}
        {/* Both stay, so that looking at one does not empty the other. */}
        {metadata.data && (
          <>
            <div hidden={tab !== "match"}>
              <Matches game={game} metadata={metadata.data} onDone={onClose} />
            </div>
            <div hidden={tab !== "edit"}>
              <OwnDetails game={game} metadata={metadata.data} onDone={onClose} />
            </div>
          </>
        )}
      </div>
    </Dialog>
  );
}

function useMetadataChanged(gameId: string) {
  const client = useQueryClient();
  return () => {
    for (const queryKey of [keys.gameMetadata(gameId), keys.metadata, keys.games]) {
      void client.invalidateQueries({ queryKey });
    }
  };
}

function Matches({
  game,
  metadata,
  onDone,
}: {
  game: AdminGame;
  metadata: AdminGameMetadata;
  onDone: () => void;
}) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const changed = useMetadataChanged(game.id);
  const [text, setText] = useState(game.title);
  const search = useMutation({ mutationFn: (title: string) => api.findMetadata(game.id, title) });
  const choose = useMutation({
    mutationFn: (choice: MetadataChoice) => api.updateGameMetadata(game.id, { choice }),
    onSuccess: () => {
      changed();
      onDone();
    },
  });
  const matches = search.data ?? metadata.matches;
  const chosen = choose.variables;
  const isCurrent = (match: MetadataMatch) =>
    metadata.state === "recognised" &&
    metadata.found?.ids.some((known) => known.service === match.service && known.id === match.id);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (text.trim()) search.mutate(text.trim());
  };
  return (
    <div className="flex flex-col gap-4">
      <p className="text-fg-muted">{t("wrong-game-help")}</p>
      <form onSubmit={submit} className="flex flex-wrap items-end gap-2">
        <Field className="min-w-0 flex-1 basis-56" label={t("wrong-game-search")}>
          {(id) => (
            <Input
              id={id}
              data-autofocus
              value={text}
              maxLength={200}
              onChange={(event) => setText(event.target.value)}
            />
          )}
        </Field>
        <Button type="submit" icon={Search} isLoading={search.isPending} disabled={!text.trim()}>
          {t("action-search")}
        </Button>
      </form>
      {search.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(search.error)}
        </p>
      )}
      {matches.length === 0 ? (
        <p role="status" className="fade-in text-fg-muted">
          {t("wrong-game-no-match")}
        </p>
      ) : (
        <ul className="fade-in flex max-h-80 flex-col divide-y divide-border overflow-y-auto rounded-md border border-border">
          {matches.map((match) => (
            <li
              key={`${match.service}-${match.id}`}
              className="flex flex-wrap items-center gap-3 px-3 py-2"
            >
              <span className="flex min-w-0 flex-1 basis-48 flex-col">
                <span className="break-words font-semibold">{match.title}</span>
                <span className="text-fg-muted tabular-nums">
                  {[match.release_year, t(`metadata-service-${match.service}`)]
                    .filter(Boolean)
                    .join(" · ")}
                </span>
              </span>
              {isCurrent(match) ? (
                <Badge tone="success" icon={CircleCheck}>
                  {t("wrong-game-current")}
                </Badge>
              ) : (
                <Button
                  size="sm"
                  aria-label={t("action-choose-named", { title: match.title })}
                  disabled={choose.isPending}
                  isLoading={
                    choose.isPending &&
                    chosen?.kind === "match" &&
                    chosen.id === match.id &&
                    chosen.service === match.service
                  }
                  onClick={() =>
                    choose.mutate({
                      kind: "match",
                      service: match.service,
                      id: match.id,
                      title: match.title,
                    })
                  }
                >
                  {t("action-choose")}
                </Button>
              )}
            </li>
          ))}
        </ul>
      )}
      <div className="flex flex-wrap gap-2">
        <Button
          icon={CircleOff}
          disabled={choose.isPending}
          onClick={() => choose.mutate({ kind: "nothing" })}
        >
          {t("action-no-match")}
        </Button>
        {metadata.is_chosen && (
          <Button
            variant="ghost"
            icon={WandSparkles}
            disabled={choose.isPending}
            onClick={() => choose.mutate({ kind: "automatic" })}
          >
            {t("action-automatic-match")}
          </Button>
        )}
      </div>
      {choose.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(choose.error)}
        </p>
      )}
    </div>
  );
}

const splitNames = (text: string): string[] =>
  text
    .split(",")
    .map((name) => name.trim())
    .filter(Boolean);
const joinNames = (names: string[] | null | undefined): string => (names ?? []).join(", ");

/** The owner's own words over the found ones. An empty field shows what was found. */
function OwnDetails({
  game,
  metadata: { own, found },
  onDone,
}: {
  game: AdminGame;
  metadata: AdminGameMetadata;
  onDone: () => void;
}) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const changed = useMetadataChanged(game.id);
  const [form, setForm] = useState({
    descriptionEn: own.description.en ?? "",
    descriptionFr: own.description.fr ?? "",
    genresEn: joinNames(own.genres?.en),
    genresFr: joinNames(own.genres?.fr),
    developers: joinNames(own.developers),
    publishers: joinNames(own.publishers),
    releaseDate: own.release_date ?? "",
  });
  type Name = keyof typeof form;
  const set = (name: Name, value: string) => setForm((current) => ({ ...current, [name]: value }));
  const save = useMutation({
    mutationFn: () => {
      const genres = { en: splitNames(form.genresEn), fr: splitNames(form.genresFr) };
      const developers = splitNames(form.developers);
      const publishers = splitNames(form.publishers);
      return api.updateGameMetadata(game.id, {
        own: {
          title: own.title,
          description: {
            en: form.descriptionEn.trim() || null,
            fr: form.descriptionFr.trim() || null,
          },
          genres: genres.en.length + genres.fr.length > 0 ? genres : null,
          developers: developers.length > 0 ? developers : null,
          publishers: publishers.length > 0 ? publishers : null,
          release_date: form.releaseDate || null,
        } satisfies OwnGameDetails,
      });
    },
    onSuccess: () => {
      changed();
      onDone();
    },
  });
  const texts: { name: Name; label: string; found: string | null | undefined }[] = [
    {
      name: "descriptionEn",
      label: t("metadata-description-en"),
      found: found?.description.en,
    },
    {
      name: "descriptionFr",
      label: t("metadata-description-fr"),
      found: found?.description.fr,
    },
  ];
  const lines: { name: Name; label: string; found: string }[] = [
    { name: "genresEn", label: t("metadata-genres-en"), found: joinNames(found?.genres.en) },
    { name: "genresFr", label: t("metadata-genres-fr"), found: joinNames(found?.genres.fr) },
    { name: "developers", label: t("metadata-developers"), found: joinNames(found?.developers) },
    { name: "publishers", label: t("metadata-publishers"), found: joinNames(found?.publishers) },
  ];
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        if (!save.isPending) save.mutate();
      }}
    >
      <p className="text-fg-muted">{t("metadata-own-help")}</p>
      {texts.map(({ name, label, found: value }) => (
        <Field key={name} label={label}>
          {(id) => (
            <Textarea
              id={id}
              rows={3}
              maxLength={5000}
              value={form[name]}
              placeholder={value ?? undefined}
              onChange={(event) => set(name, event.target.value)}
            />
          )}
        </Field>
      ))}
      <div className="grid gap-4 sm:grid-cols-2">
        {lines.map(({ name, label, found: value }) => (
          <Field key={name} label={label}>
            {(id) => (
              <Input
                id={id}
                value={form[name]}
                placeholder={value || undefined}
                onChange={(event) => set(name, event.target.value)}
              />
            )}
          </Field>
        ))}
        <Field label={t("metadata-release-date")}>
          {(id) => (
            <Input
              id={id}
              type="date"
              value={form.releaseDate}
              onChange={(event) => set("releaseDate", event.target.value)}
            />
          )}
        </Field>
      </div>
      <p className="text-fg-muted">{t("metadata-lists-help")}</p>
      {save.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(save.error)}
        </p>
      )}
      <Button type="submit" variant="accent" className="self-end" isLoading={save.isPending}>
        {t("action-save")}
      </Button>
    </form>
  );
}
