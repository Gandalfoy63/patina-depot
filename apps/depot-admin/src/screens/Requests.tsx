import type { AdminRequest } from "@patina/bindings/AdminRequest";
import type { RequestStatus } from "@patina/bindings/RequestStatus";
import {
  Badge,
  Button,
  Dialog,
  EmptyState,
  ErrorState,
  Field,
  Input,
  Select,
  Skeleton,
} from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, CircleCheck, CircleX, Inbox, PackageCheck, X } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const SKELETON_ROWS = 2;
const MAX_REASON_CHARACTERS = 300;

function isOpen(status: RequestStatus): boolean {
  return status !== "ready" && status !== "declined" && status !== "cancelled";
}

export function Requests() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const requests = useQuery({ queryKey: keys.requests, queryFn: api.requests });
  // Loaded with the page, so the Mark ready dialog opens with its game list
  // in place and focused.
  useQuery({ queryKey: keys.games, queryFn: api.games });
  const [fulfilling, setFulfilling] = useState<AdminRequest | null>(null);
  const [declining, setDeclining] = useState<AdminRequest | null>(null);

  const toAnswer = requests.data?.filter((request) => request.status === "requested") ?? [];
  const inProgress =
    requests.data?.filter((request) => isOpen(request.status) && request.status !== "requested") ??
    [];
  const closed = requests.data?.filter((request) => !isOpen(request.status)) ?? [];
  const sections = [
    { title: t("requests-to-answer"), items: toAnswer },
    { title: t("requests-in-progress"), items: inProgress },
    { title: t("requests-closed"), items: closed },
  ].filter((section) => section.items.length > 0);

  return (
    <>
      <header>
        <h1 className="text-2xl font-semibold">{t("nav-requests")}</h1>
        <p className="text-fg-muted">{t("requests-description")}</p>
      </header>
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
      {sections.map((section) => (
        <section key={section.title} className="flex flex-col gap-3">
          <h2 className="font-semibold text-fg-muted">{section.title}</h2>
          {section.items.map((request) => (
            <RequestCard
              key={request.id}
              request={request}
              onFulfil={() => setFulfilling(request)}
              onDecline={() => setDeclining(request)}
            />
          ))}
        </section>
      ))}
      {fulfilling && <FulfilDialog request={fulfilling} onClose={() => setFulfilling(null)} />}
      {declining && <DeclineDialog request={declining} onClose={() => setDeclining(null)} />}
    </>
  );
}

function useRefreshRequests() {
  const client = useQueryClient();
  return () => {
    void client.invalidateQueries({ queryKey: keys.requests });
    void client.invalidateQueries({ queryKey: keys.dashboard });
    void client.invalidateQueries({ queryKey: keys.users });
  };
}

function requestTitle(request: AdminRequest, t: ReturnType<typeof useI18n>["t"]): string {
  return request.kind === "system_file" && request.system_kind
    ? t(`system-kind-${request.system_kind}`)
    : request.title;
}

function RequestCard({
  request,
  onFulfil,
  onDecline,
}: {
  request: AdminRequest;
  onFulfil: () => void;
  onDecline: () => void;
}) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshRequests();
  const approve = useMutation({
    mutationFn: () => api.approveRequest(request.id),
    onSuccess: refresh,
  });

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
        <StatusBadge status={request.status} />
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
            <Button icon={PackageCheck} disabled={approve.isPending} onClick={onFulfil}>
              {t("action-mark-ready")}
            </Button>
          </>
        )}
      </header>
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
      {approve.isError && (
        <p role="alert" className="text-danger">
          {errorMessage(approve.error)}
        </p>
      )}
    </article>
  );
}

function StatusBadge({ status }: { status: RequestStatus }) {
  const { t } = useI18n();
  if (status === "ready") {
    return (
      <Badge tone="success" icon={CircleCheck}>
        {t("request-status-ready")}
      </Badge>
    );
  }
  if (status === "declined" || status === "cancelled") {
    return <Badge icon={CircleX}>{t(`request-status-${status}`)}</Badge>;
  }
  return (
    <Badge tone={status === "requested" ? "warning" : "info"}>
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
      refresh();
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
        {isGame && games.isError && <p className="text-danger">{errorMessage(games.error)}</p>}
        {isGame && games.isSuccess && candidates.length === 0 && (
          <p className="text-fg-muted">{t("fulfil-no-games")}</p>
        )}
        {isGame && candidates.length > 0 && (
          <Field label={t("fulfil-game")}>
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
          <p role="alert" className="text-danger">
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
      refresh();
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
          <p role="alert" className="text-danger">
            {errorMessage(decline.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}
