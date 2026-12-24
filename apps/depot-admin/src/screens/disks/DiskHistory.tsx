import type { AdminGame } from "@patina/bindings/AdminGame";
import type { DiskMove } from "@patina/bindings/DiskMove";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { Badge, Button, EmptyState, Select } from "@patina/ui";
import { useInfiniteQuery, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  ArrowRight,
  CircleAlert,
  Copy,
  Gamepad2,
  History,
  LoaderCircle,
  RotateCcw,
  Undo2,
} from "lucide-react";
import { useDeferredValue, useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { api, gameArtUrl } from "../../lib/api";
import { formatBytes, formatDate } from "../../lib/format";
import { keys } from "../../lib/queries";
import { isBusy, useDiskError, useRefreshOn } from "./disk";
import { PagedList, SEARCH_FROM } from "./ItemList";
import { SearchInput } from "./SearchInput";

const UNDOING_REFRESH_MS = 3_000;
/** New games get their pictures a little after they arrive. */
const COVERS_REFRESH_MS = 30_000;

/** Every game that went in: from where, to where, and the way back. */
export function DiskHistory({ disks }: { disks: ImportDisk[] }) {
  const { t } = useI18n();
  const [diskName, setDiskName] = useState("");
  const [text, setText] = useState("");
  const search = useDeferredValue(text.trim());
  const sum = disks.reduce((total, { counts }) => total + counts.imported + counts.failed, 0);
  useRefreshOn(sum, keys.diskHistory);
  const history = useInfiniteQuery({
    queryKey: [...keys.diskHistory, diskName, search],
    queryFn: ({ pageParam }) => api.diskHistory(diskName, search, pageParam),
    placeholderData: (previous) => previous,
    initialPageParam: null as number | null,
    getNextPageParam: (page) => page.next_cursor,
    refetchInterval: (query) =>
      query.state.data?.pages.some((page) =>
        page.moves.some((move) => move.state.kind === "undoing"),
      )
        ? UNDOING_REFRESH_MS
        : false,
  });
  const games = useQuery({
    queryKey: keys.games,
    queryFn: api.games,
    refetchInterval: disks.some(isBusy) ? COVERS_REFRESH_MS : false,
  });
  const moves = history.data?.pages.flatMap((page) => page.moves) ?? [];
  const byPlace = new Map(games.data?.map((game) => [game.location, game]));
  const byTitle = new Map(games.data?.map((game) => [game.title.toLocaleLowerCase(), game]));

  return (
    <>
      <div className="flex flex-wrap gap-3">
        {(sum >= SEARCH_FROM || text !== "") && (
          <SearchInput
            className="w-full max-w-sm"
            label={t("disk-history-search")}
            value={text}
            onChange={setText}
          />
        )}
        {disks.length > 1 && (
          <Select
            aria-label={t("disk-history-filter")}
            value={diskName}
            onChange={setDiskName}
            options={[
              { value: "", label: t("disk-history-all") },
              ...disks.map(({ name }) => ({ value: name, label: name })),
            ]}
          />
        )}
      </div>
      {history.isSuccess && search === "" && moves.length === 0 ? (
        <EmptyState
          className="py-8"
          icon={History}
          title={t("disk-history-empty")}
          description={t("disk-history-empty-help")}
        />
      ) : (
        <PagedList query={history} isEmpty={moves.length === 0}>
          <ul className="flex flex-col divide-y divide-border">
            {moves.map((move) => (
              <Move
                key={move.id}
                move={move}
                game={byPlace.get(move.destination) ?? byTitle.get(move.title.toLocaleLowerCase())}
              />
            ))}
          </ul>
        </PagedList>
      )}
    </>
  );
}

function Move({ move, game }: { move: DiskMove; game: AdminGame | undefined }) {
  const { t, locale } = useI18n();
  const errorMessage = useDiskError();
  const client = useQueryClient();
  const undo = useMutation({
    mutationFn: () => api.undoDiskMove(move.id),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: keys.disks });
      void client.invalidateQueries({ queryKey: keys.games });
      return client.invalidateQueries({ queryKey: keys.diskHistory });
    },
  });
  const { state } = move;
  const facts = [
    move.kind === "game" ? null : t(`disk-kind-${move.kind}`),
    formatBytes(move.size_bytes, locale),
    formatDate(move.finished_at ?? move.started_at, locale),
  ].filter((fact) => fact !== null);
  return (
    <li className="flex flex-col gap-2 py-3 first:pt-0 last:pb-0">
      <div className="flex flex-wrap items-start gap-3">
        <Cover game={game} />
        <div className="flex min-w-0 flex-1 basis-56 flex-col gap-1">
          <span className="flex flex-wrap items-center gap-2">
            <span className="break-words font-semibold">{move.title}</span>
            {(state.kind === "moving" || state.kind === "undoing") && (
              <Badge
                tone="info"
                leading={<LoaderCircle size={12} className="animate-spin" aria-hidden />}
              >
                {t(`disk-move-${state.kind}`)}
              </Badge>
            )}
            {state.kind === "undone" && <Badge icon={RotateCcw}>{t("disk-move-undone")}</Badge>}
            {state.kind === "failed" && (
              <Badge tone="danger" icon={CircleAlert}>
                {t("disk-move-failed")}
              </Badge>
            )}
            {move.was_copied && <Badge icon={Copy}>{t("disk-move-copied")}</Badge>}
          </span>
          <span className="text-fg-muted tabular-nums">{facts.join(" · ")}</span>
          <span className="flex flex-wrap items-center gap-x-2 font-mono text-fg-subtle text-xs">
            <span className="sr-only">{t("disk-move-from")}</span>
            <span className="break-all">
              {move.disk}/{move.path}
            </span>
            <ArrowRight size={12} className="shrink-0" aria-hidden />
            <span className="sr-only">{t("disk-move-to")}</span>
            <span className="break-all">{move.destination}</span>
          </span>
        </div>
        {move.can_undo && (
          <Button
            size="sm"
            variant="ghost"
            icon={Undo2}
            aria-label={t("action-undo-named", { title: move.title })}
            isLoading={undo.isPending}
            onClick={() => undo.mutate()}
          >
            {t("action-undo")}
          </Button>
        )}
      </div>
      {state.kind === "failed" && <p className="text-danger">{t(`disk-problem-${state.code}`)}</p>}
      {undo.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(undo.error, "disk-undo-conflict")}
        </p>
      )}
    </li>
  );
}

function Cover({ game }: { game: AdminGame | undefined }) {
  const [isBroken, setIsBroken] = useState(false);
  return (
    <span className="flex aspect-2/3 w-12 shrink-0 items-center justify-center overflow-hidden rounded-sm border border-border bg-canvas">
      {game?.art.has_cover && !isBroken ? (
        <img
          src={gameArtUrl(game, "cover")}
          alt=""
          loading="lazy"
          decoding="async"
          className="size-full object-cover"
          onError={() => setIsBroken(true)}
        />
      ) : (
        <Gamepad2 size={18} className="text-fg-subtle" aria-hidden />
      )}
    </span>
  );
}
