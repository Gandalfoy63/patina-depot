import type { AdminRequest } from "@patina/bindings/AdminRequest";
import type { Platform } from "@patina/bindings/Platform";
import type { ReleaseCandidate } from "@patina/bindings/ReleaseCandidate";
import type { RequestStatus } from "@patina/bindings/RequestStatus";
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  EmptyState,
  ErrorState,
  Field,
  Input,
  MotionList,
  Progress,
  Select,
  Skeleton,
} from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Check,
  CircleCheck,
  CircleX,
  Download,
  Inbox,
  ListFilter,
  Magnet,
  PackageCheck,
  Search,
  X,
} from "lucide-react";
import { useState } from "react";
import { Link } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatBytes, formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const SKELETON_ROWS = 2;
/** While something is being searched or downloaded, the page follows it. */
const ACTIVE_REFRESH_MS = 10_000;
const ACTIVE_STATUSES: RequestStatus[] = ["searching", "found", "downloading", "importing"];
const MAX_REASON_CHARACTERS = 300;

function isOpen(status: RequestStatus): boolean {
  return status !== "ready" && status !== "declined" && status !== "cancelled";
}

export function Requests() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const requests = useQuery({
    queryKey: keys.requests,
    queryFn: api.requests,
    refetchInterval: (query) =>
      query.state.data?.some((request) => ACTIVE_STATUSES.includes(request.status))
        ? ACTIVE_REFRESH_MS
        : false,
  });
  const acquisition = useQuery({ queryKey: keys.acquisition, queryFn: api.acquisition });
  const canSearch = acquisition.data?.is_enabled === true;
  const [isAddingMagnet, setIsAddingMagnet] = useState(false);
  const [browsing, setBrowsing] = useState<AdminRequest | null>(null);
  // Loaded with the page, so the Mark ready dialog opens with its game list
  // in place and focused.
  useQuery({ queryKey: keys.games, queryFn: api.games });
  const [fulfilling, setFulfilling] = useState<AdminRequest | null>(null);
  const [declining, setDeclining] = useState<AdminRequest | null>(null);

  const [query, setQuery] = useState("");
  const [platform, setPlatform] = useState("");
  const platforms = [...new Set((requests.data ?? []).map((request) => request.platform))]
    .map((value) => ({ value: value as string, label: t(`platform-${value}`) }))
    .sort((left, right) => left.label.localeCompare(right.label));
  const needle = query.trim().toLocaleLowerCase();
  const shown = (requests.data ?? []).filter(
    (request) =>
      (platform === "" || request.platform === platform) &&
      requestTitle(request, t).toLocaleLowerCase().includes(needle),
  );
  const toAnswer = shown.filter((request) => request.status === "requested");
  const inProgress = shown.filter(
    (request) => isOpen(request.status) && request.status !== "requested",
  );
  const closed = shown.filter((request) => !isOpen(request.status));
  const sections = [
    { title: t("requests-to-answer"), items: toAnswer },
    { title: t("requests-in-progress"), items: inProgress },
    { title: t("requests-closed"), items: closed },
  ].filter((section) => section.items.length > 0);

  return (
    <>
      <header className="flex flex-wrap items-start gap-4">
        <div className="min-w-0 flex-1">
          <h1 className="text-2xl font-semibold">{t("nav-requests")}</h1>
          <p className="text-fg-muted">{t("requests-description")}</p>
        </div>
        <Button icon={Magnet} onClick={() => setIsAddingMagnet(true)}>
          {t("action-add-magnet")}
        </Button>
      </header>
      {requests.data && requests.data.length > 0 && (
        <div className="flex flex-wrap items-center gap-4">
          <Input
            type="search"
            className="max-w-72"
            aria-label={t("requests-search")}
            placeholder={t("requests-search")}
            value={query}
            onChange={(event) => setQuery(event.target.value)}
          />
          <Select
            aria-label={t("field-platform")}
            options={[{ value: "", label: t("games-all-platforms") }, ...platforms]}
            value={platform}
            onChange={setPlatform}
          />
        </div>
      )}
      {requests.data && requests.data.length > 0 && shown.length === 0 && (
        <EmptyState icon={Search} title={t("requests-no-match")} />
      )}
      {requests.isPending && (
        <div className="flex flex-col gap-4">
          {Array.from({ length: SKELETON_ROWS }, (_, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
            <Skeleton key={index} className="h-32" />
          ))}
        </div>
      )}
      {requests.isError && (
        <ErrorState
          title={t("requests-error")}
          message={errorMessage(requests.error)}
          action={<Button onClick={() => void requests.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {requests.isSuccess && requests.data.length === 0 && (
        <EmptyState
          icon={Inbox}
          title={t("requests-empty")}
          description={t("requests-empty-help")}
        />
      )}
      {requests.data && (
        <MotionList
          items={sections}
          itemKey={(section) => section.title}
          className="flex flex-col gap-6"
          isStaggered
        >
          {(section) => (
            <section className="flex flex-col gap-3">
              <h2 className="font-semibold text-fg-muted">{section.title}</h2>
              <MotionList
                items={section.items}
                itemKey={(request) => request.id}
                className="flex flex-col gap-3"
              >
                {(request) => (
                  <RequestCard
                    request={request}
                    onFulfil={() => setFulfilling(request)}
                    onDecline={() => setDeclining(request)}
                    canSearch={canSearch}
                    onBrowse={() => setBrowsing(request)}
                  />
                )}
              </MotionList>
            </section>
          )}
        </MotionList>
      )}
      {fulfilling && <FulfilDialog request={fulfilling} onClose={() => setFulfilling(null)} />}
      {declining && <DeclineDialog request={declining} onClose={() => setDeclining(null)} />}
      {isAddingMagnet && (
        <MagnetDialog
          isReady={acquisition.data?.has_download_client}
          onClose={() => setIsAddingMagnet(false)}
        />
      )}
      {browsing && <ReleasesDialog request={browsing} onClose={() => setBrowsing(null)} />}
    </>
  );
}

/** The name in a magnet link, made readable; empty without one. */
function magnetName(link: string): string {
  const query = link.trim().replace(/^magnet:\?/i, "");
  return (new URLSearchParams(query).get("dn") ?? "").replace(/[._]+/g, " ").trim();
}

function useRefreshRequests() {
  const client = useQueryClient();
  // Resolves once the list is up to date, so a card's button stays busy until
  // the card leaves instead of coming back for a moment.
  return () => {
    void client.invalidateQueries({ queryKey: keys.dashboard });
    void client.invalidateQueries({ queryKey: keys.users });
    return client.invalidateQueries({ queryKey: keys.requests });
  };
}

function requestTitle(request: AdminRequest, t: ReturnType<typeof useI18n>["t"]): string {
  return request.kind === "system_file" && request.system_kind
    ? t(`system-kind-${request.system_kind}`)
    : request.title;
}

function RequestCard({
  request,
  canSearch,
  onFulfil,
  onDecline,
  onBrowse,
}: {
  request: AdminRequest;
  canSearch: boolean;
  onFulfil: () => void;
  onDecline: () => void;
  onBrowse: () => void;
}) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshRequests();
  const approve = useMutation({
    mutationFn: () => api.approveRequest(request.id),
    onSuccess: refresh,
  });
  const search = useMutation({
    mutationFn: () => api.searchRequest(request.id),
    onSuccess: refresh,
  });
  const isSearchable =
    canSearch &&
    request.kind === "game" &&
    (request.status === "approved" || request.status === "searching");
  const failure = approve.error ?? search.error;

  return (
    <article className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6">
      <header className="flex flex-wrap items-start gap-4">
        <div className="flex min-w-0 flex-1 flex-col">
          <h3 className="truncate text-lg font-semibold">{requestTitle(request, t)}</h3>
          <p className="text-fg-muted">
            {t(`platform-${request.platform}`)}
            {request.catalog_key ? ` · ${request.catalog_key}` : ""}
          </p>
        </div>
        <StatusBadge key={request.status} status={request.status} />
        {isOpen(request.status) && (
          <>
            <Button variant="ghost" icon={X} disabled={approve.isPending} onClick={onDecline}>
              {t("action-decline")}
            </Button>
            {request.status === "requested" && (
              <Button icon={Check} isLoading={approve.isPending} onClick={() => approve.mutate()}>
                {t("action-approve-request")}
              </Button>
            )}
            {isSearchable && (
              <>
                <Button icon={ListFilter} variant="ghost" onClick={onBrowse}>
                  {t("action-see-releases")}
                </Button>
                <Button icon={Search} isLoading={search.isPending} onClick={() => search.mutate()}>
                  {t("action-search-now")}
                </Button>
              </>
            )}
            <Button icon={PackageCheck} disabled={approve.isPending} onClick={onFulfil}>
              {t("action-mark-ready")}
            </Button>
          </>
        )}
      </header>
      {request.status === "downloading" && request.progress !== null && (
        <div className="flex items-center gap-3">
          <Progress value={request.progress} label={t("request-download-progress")} />
          <span className="text-fg-muted text-sm tabular-nums">
            {Math.round(request.progress * 100)}%
          </span>
        </div>
      )}
      {request.acquisition_note && isOpen(request.status) && (
        <p className="text-fg-muted">{t(`acquisition-note-${request.acquisition_note}`)}</p>
      )}
      <ul className="flex flex-col gap-1">
        {request.followers.map((follower) => (
          <li key={follower.user_id} className="flex flex-col">
            <span>
              {follower.is_requester
                ? t("request-asked-by", {
                    name: follower.display_name,
                    date: formatDate(follower.followed_at, locale),
                  })
                : t("request-followed-by", {
                    name: follower.display_name,
                    date: formatDate(follower.followed_at, locale),
                  })}
            </span>
            {follower.note && <span className="text-fg-muted">"{follower.note}"</span>}
          </li>
        ))}
        {request.followers.length === 0 && (
          <li className="text-fg-muted">{t("request-no-followers")}</li>
        )}
      </ul>
      <p className="text-fg-subtle text-sm">
        {request.events
          .map((event) => `${t(`request-status-${event.status}`)} ${formatDate(event.at, locale)}`)
          .join(" · ")}
      </p>
      {request.status === "declined" && request.decline_reason && (
        <p className="text-fg-muted">{t("request-reason", { reason: request.decline_reason })}</p>
      )}
      {failure && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(failure)}
        </p>
      )}
    </article>
  );
}

function StatusBadge({ status }: { status: RequestStatus }) {
  const { t } = useI18n();
  if (status === "ready") {
    return (
      <Badge tone="success" icon={CircleCheck} className="land-in">
        {t("request-status-ready")}
      </Badge>
    );
  }
  if (status === "declined" || status === "cancelled") {
    return (
      <Badge icon={CircleX} className="land-in">
        {t(`request-status-${status}`)}
      </Badge>
    );
  }
  return (
    <Badge tone={status === "requested" ? "warning" : "info"} className="land-in">
      {t(`request-status-${status}`)}
    </Badge>
  );
}

/** Marks a request ready. A game request names the game that answers it. */
function FulfilDialog({ request, onClose }: { request: AdminRequest; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshRequests();
  const isGame = request.kind === "game";
  const games = useQuery({ queryKey: keys.games, queryFn: api.games, enabled: isGame });
  // One entry per game: its current build stands for it.
  const candidates =
    games.data
      ?.filter((game) => game.is_current_build)
      .sort(
        (left, right) =>
          Number(right.platform === request.platform) -
            Number(left.platform === request.platform) || left.title.localeCompare(right.title),
      ) ?? [];
  const guess = candidates.find(
    (game) =>
      game.platform === request.platform &&
      game.title.toLowerCase() === request.title.toLowerCase(),
  );
  const [gameId, setGameId] = useState<string>("");
  const chosen = gameId || guess?.family_id || "";
  const fulfil = useMutation({
    mutationFn: () => api.fulfilRequest(request.id, isGame ? chosen : null),
    onSuccess: () => {
      void refresh();
      onClose();
    },
  });

  return (
    <Dialog
      isOpen
      title={t("fulfil-title", { title: requestTitle(request, t) })}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            icon={PackageCheck}
            isLoading={fulfil.isPending}
            disabled={isGame && !chosen}
            onClick={() => fulfil.mutate()}
          >
            {t("action-mark-ready")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p>{isGame ? t("fulfil-help-game") : t("fulfil-help-system")}</p>
        {isGame && games.isPending && <Skeleton className="h-10" />}
        {isGame && games.isError && (
          <p className="fade-in text-danger">{errorMessage(games.error)}</p>
        )}
        {isGame && games.isSuccess && candidates.length === 0 && (
          <p className="text-fg-muted">{t("fulfil-no-games")}</p>
        )}
        {isGame && candidates.length > 0 && (
          <Field label={t("fulfil-game")} className="fade-in">
            {(id) => (
              <Select
                id={id}
                data-autofocus
                options={[
                  { value: "", label: t("fulfil-choose") },
                  ...candidates.map((game) => ({
                    value: game.family_id,
                    label: `${game.title} (${t(`platform-${game.platform}`)})`,
                  })),
                ]}
                value={chosen}
                onChange={setGameId}
              />
            )}
          </Field>
        )}
        {fulfil.isError && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(fulfil.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function DeclineDialog({ request, onClose }: { request: AdminRequest; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshRequests();
  const [reason, setReason] = useState("");
  const decline = useMutation({
    mutationFn: () => api.declineRequest(request.id, reason.trim() || null),
    onSuccess: () => {
      void refresh();
      onClose();
    },
  });

  return (
    <Dialog
      isOpen
      title={t("decline-title", { title: requestTitle(request, t) })}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            variant="danger"
            icon={X}
            isLoading={decline.isPending}
            onClick={() => decline.mutate()}
          >
            {t("action-decline")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <Field label={t("decline-reason")} description={t("decline-reason-help")}>
          {(id) => (
            <Input
              id={id}
              data-autofocus
              value={reason}
              maxLength={MAX_REASON_CHARACTERS}
              onChange={(event) => setReason(event.target.value)}
            />
          )}
        </Field>
        {decline.isError && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(decline.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function ReleaseRow({
  release,
  request,
  canGrab,
  onGrabbed,
}: {
  release: ReleaseCandidate;
  request: AdminRequest;
  canGrab: boolean;
  onGrabbed: () => void;
}) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const grab = useMutation({
    mutationFn: () => api.grabRelease(request.id, release.id),
    onSuccess: onGrabbed,
  });
  const details = [
    release.source,
    release.size_bytes === null ? null : formatBytes(release.size_bytes, locale),
    release.seeders === null ? null : t("release-seeders", { count: release.seeders }),
    release.published_at === null ? null : formatDate(release.published_at, locale),
  ].filter((part) => part !== null);
  return (
    <li className="flex flex-col gap-2 px-4 py-3">
      <div className="flex items-start gap-3">
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="break-words font-semibold">{release.title}</span>
          <span className="text-fg-muted text-sm tabular-nums">{details.join(" · ")}</span>
        </div>
        {release.is_grabbed ? (
          <Badge tone="info" icon={Download}>
            {t("release-grabbed")}
          </Badge>
        ) : release.rejections.length === 0 ? (
          <Badge tone="success" icon={Check}>
            {t("release-score", { score: release.score })}
          </Badge>
        ) : null}
        {canGrab && !release.is_grabbed && (
          <Button
            size="sm"
            icon={Download}
            isLoading={grab.isPending}
            onClick={() => grab.mutate()}
          >
            {t("action-download-release")}
          </Button>
        )}
      </div>
      {release.rejections.length > 0 && (
        <div className="flex flex-wrap gap-2">
          {release.rejections.map((rejection) => (
            <Badge key={rejection} icon={CircleX}>
              {t(`rejection-${rejection}`)}
            </Badge>
          ))}
        </div>
      )}
      {grab.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(grab.error)}
        </p>
      )}
    </li>
  );
}

/** Downloads a magnet link the owner has, without a search. */
function MagnetDialog({ isReady, onClose }: { isReady: boolean | undefined; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshRequests();
  const imports = useQuery({ queryKey: keys.imports, queryFn: api.imports });
  const [magnet, setMagnet] = useState("");
  const [title, setTitle] = useState("");
  const [platform, setPlatform] = useState<Platform>("pc");
  const add = useMutation({
    mutationFn: () => api.addMagnet({ magnet: magnet.trim(), title: title.trim(), platform }),
    onSuccess: () => {
      void refresh();
      onClose();
    },
  });
  const changeMagnet = (value: string) => {
    setMagnet(value);
    // Most links carry the torrent's name.
    if (title === "") setTitle(magnetName(value));
  };
  return (
    <Dialog
      isOpen
      title={t("magnet-title")}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            icon={Download}
            disabled={!isReady || !magnet.trim().startsWith("magnet:?") || title.trim() === ""}
            isLoading={add.isPending}
            onClick={() => add.mutate()}
          >
            {t("action-download-release")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-fg-muted">{t("magnet-help")}</p>
        {isReady === false && (
          <p className="text-danger">
            {t("magnet-needs-client")}{" "}
            <Link to="/settings/downloads" className="text-accent hover:underline">
              {t("magnet-open-settings")}
            </Link>
          </p>
        )}
        <Field label={t("field-magnet")}>
          {(id) => (
            <Input
              id={id}
              data-autofocus
              value={magnet}
              autoComplete="off"
              spellCheck={false}
              placeholder="magnet:?xt="
              onChange={(event) => changeMagnet(event.target.value)}
            />
          )}
        </Field>
        <Field label={t("field-title")}>
          {(id) => (
            <Input id={id} value={title} onChange={(event) => setTitle(event.target.value)} />
          )}
        </Field>
        {imports.isPending && <Skeleton className="h-10" />}
        {imports.isError && <p className="text-danger">{errorMessage(imports.error)}</p>}
        {imports.isSuccess && (
          <Field label={t("field-platform")}>
            {(id) => (
              <Select
                id={id}
                options={imports.data.platforms.map((choice) => ({
                  value: choice.platform,
                  label: t(`platform-${choice.platform}`),
                }))}
                value={platform}
                onChange={(value) => setPlatform(value as Platform)}
              />
            )}
          </Field>
        )}
        {add.isError && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(add.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}

type ReleaseSort = "best" | "seeders" | "newest" | "smallest";
const RELEASE_SORTS: ReleaseSort[] = ["best", "seeders", "newest", "smallest"];
const COMPARE_RELEASES: Record<
  ReleaseSort,
  (left: ReleaseCandidate, right: ReleaseCandidate) => number
> = {
  best: (left, right) =>
    Number(left.rejections.length > 0) - Number(right.rejections.length > 0) ||
    right.score - left.score,
  seeders: (left, right) => (right.seeders ?? -1) - (left.seeders ?? -1),
  newest: (left, right) => (right.published_at ?? 0) - (left.published_at ?? 0),
  smallest: (left, right) =>
    (left.size_bytes ?? Number.MAX_SAFE_INTEGER) - (right.size_bytes ?? Number.MAX_SAFE_INTEGER),
};

/** Every release the last search found, with why each was turned down. */
function ReleasesDialog({ request, onClose }: { request: AdminRequest; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshRequests();
  const releases = useQuery({
    queryKey: keys.releases(request.id),
    queryFn: () => api.requestReleases(request.id),
  });
  const canGrab = request.status === "searching";
  const [text, setText] = useState("");
  const [source, setSource] = useState("");
  const [sort, setSort] = useState<ReleaseSort>("best");
  const [isOnlyAccepted, setIsOnlyAccepted] = useState(false);
  const sources = [...new Set((releases.data ?? []).map((release) => release.source))].sort();
  // Every word typed must be in the name: "gog 1.6" finds both.
  const words = text.toLocaleLowerCase().split(/\s+/).filter(Boolean);
  const shown = (releases.data ?? [])
    .filter(
      (release) =>
        words.every((word) => release.title.toLocaleLowerCase().includes(word)) &&
        (source === "" || release.source === source) &&
        (!isOnlyAccepted || release.rejections.length === 0),
    )
    .sort(COMPARE_RELEASES[sort]);
  return (
    <Dialog
      isOpen
      size="lg"
      title={t("releases-title", { title: requestTitle(request, t) })}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <Button variant="ghost" onClick={onClose}>
          {t("action-close")}
        </Button>
      }
    >
      <p className="text-fg-muted">{t("releases-description")}</p>
      {releases.isPending && <Skeleton className="h-40" />}
      {releases.isError && (
        <ErrorState
          title={t("releases-error")}
          message={errorMessage(releases.error)}
          action={<Button onClick={() => void releases.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {releases.data?.length === 0 && (
        <EmptyState
          icon={Search}
          title={t("releases-empty")}
          description={t("releases-empty-help")}
        />
      )}
      {releases.data && releases.data.length > 0 && (
        <div className="my-4 flex flex-wrap items-center gap-3">
          <Input
            type="search"
            className="max-w-60"
            aria-label={t("releases-filter")}
            placeholder={t("releases-filter")}
            value={text}
            onChange={(event) => setText(event.target.value)}
          />
          {sources.length > 1 && (
            <Select
              aria-label={t("releases-source")}
              options={[
                { value: "", label: t("releases-all-sources") },
                ...sources.map((value) => ({ value, label: value })),
              ]}
              value={source}
              onChange={setSource}
            />
          )}
          <Select
            aria-label={t("games-sort")}
            options={RELEASE_SORTS.map((value) => ({ value, label: t(`releases-sort-${value}`) }))}
            value={sort}
            onChange={(value) => setSort(value as ReleaseSort)}
          />
          <Checkbox
            label={t("releases-only-accepted")}
            checked={isOnlyAccepted}
            onChange={setIsOnlyAccepted}
          />
        </div>
      )}
      {releases.data && releases.data.length > 0 && shown.length === 0 && (
        <EmptyState icon={Search} title={t("releases-no-match")} />
      )}
      {shown.length > 0 && (
        <ul className="fade-in flex max-h-[60vh] flex-col divide-y divide-border overflow-y-auto rounded-md border border-border">
          {shown.map((release) => (
            <ReleaseRow
              key={release.id}
              release={release}
              request={request}
              canGrab={canGrab}
              onGrabbed={() => {
                void refresh();
                onClose();
              }}
            />
          ))}
        </ul>
      )}
    </Dialog>
  );
}
