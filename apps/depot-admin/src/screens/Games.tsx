import type { AdminGame } from "@patina/bindings/AdminGame";
import type { AdminSystemFile } from "@patina/bindings/AdminSystemFile";
import type { ExecutableCandidate } from "@patina/bindings/ExecutableCandidate";
import type { UpdateGameRequest } from "@patina/bindings/UpdateGameRequest";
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
  Tabs,
} from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  CircleCheck,
  Cpu,
  Gamepad2,
  History,
  Layers,
  LoaderCircle,
  Search,
  Trash2,
  TriangleAlert,
  Wrench,
} from "lucide-react";
import { useState } from "react";
import { useSearchParams } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api, gameArtUrl } from "../lib/api";
import { formatBytes } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";
import { GameAbout, MetadataPanel, useMetadata, WrongGameDialog } from "./GameMetadata";

type Filter = "all" | "review" | "ready" | "missing" | "unrecognised";
const FILTERS: Filter[] = ["all", "review", "ready", "missing", "unrecognised"];
const SKELETON_CARDS = 12;
const GRID = "grid grid-cols-[repeat(auto-fill,minmax(10rem,1fr))] gap-x-4 gap-y-6";

type Sort = "title" | "added" | "size";
const SORTS: Sort[] = ["title", "added", "size"];
const COMPARE: Record<Sort, (left: AdminGame, right: AdminGame) => number> = {
  title: (left, right) => left.title.localeCompare(right.title),
  added: (left, right) => right.added_at - left.added_at,
  size: (left, right) => right.size_bytes - left.size_bytes,
};

function matchesFilter(
  game: AdminGame,
  filter: Filter,
  unrecognised: ReadonlySet<string>,
): boolean {
  if (filter === "unrecognised") return unrecognised.has(game.id);
  if (filter === "missing") return game.is_missing;
  if (filter === "all") return true;
  return game.status === filter && !game.is_missing;
}

export function Games() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const [params, setParams] = useSearchParams();
  const filterParam = params.get("status");
  const filter: Filter = FILTERS.includes(filterParam as Filter) ? (filterParam as Filter) : "all";
  const [query, setQuery] = useState("");
  const [editingId, setEditingId] = useState<string | null>(null);
  const [deletingId, setDeletingId] = useState<string | null>(null);
  const games = useQuery({ queryKey: keys.games, queryFn: api.games });
  const metadata = useMetadata();
  const unrecognisedGames = metadata.data?.unrecognised_games ?? [];
  const unrecognised = new Set(unrecognisedGames.map((game) => game.id));

  // Kept in the address, so a reload or a shared link shows the same games.
  const setParam = (name: string, value: string) =>
    setParams(
      (current) => {
        if (value) current.set(name, value);
        else current.delete(name);
        return current;
      },
      { replace: true },
    );
  const setFilter = (next: Filter) => setParam("status", next === "all" ? "" : next);
  const platform = params.get("platform") ?? "";
  const sortParam = params.get("sort");
  const sort: Sort = SORTS.includes(sortParam as Sort) ? (sortParam as Sort) : "title";
  const platforms = [...new Set((games.data ?? []).map((game) => game.platform))]
    .map((value) => ({ value: value as string, label: t(`platform-${value}`) }))
    .sort((left, right) => left.label.localeCompare(right.label));
  const needle = query.trim().toLocaleLowerCase();
  const visible = (games.data ?? [])
    .filter(
      (game) =>
        matchesFilter(game, filter, unrecognised) &&
        (platform === "" || game.platform === platform) &&
        game.title.toLocaleLowerCase().includes(needle),
    )
    .sort(COMPARE[sort]);
  const editing = games.data?.find((game) => game.id === editingId) ?? null;
  const deleting = games.data?.find((game) => game.id === deletingId) ?? null;

  return (
    <>
      <header className="flex flex-col gap-4">
        <h1 className="text-2xl font-semibold">{t("nav-games")}</h1>
        <MetadataPanel />
        <div className="flex flex-wrap items-center gap-4">
          <Tabs
            className="max-w-full overflow-x-auto overflow-y-hidden"
            label={t("games-filter-label")}
            selected={filter}
            onSelect={setFilter}
            tabs={FILTERS.map((value) => ({
              id: value,
              label: t(`games-filter-${value}`),
            }))}
          />
          <Select
            aria-label={t("field-platform")}
            options={[{ value: "", label: t("games-all-platforms") }, ...platforms]}
            value={platforms.some((choice) => choice.value === platform) ? platform : ""}
            onChange={(value) => setParam("platform", value)}
          />
          <Select
            aria-label={t("games-sort")}
            options={SORTS.map((value) => ({ value, label: t(`games-sort-${value}`) }))}
            value={sort}
            onChange={(value) => setParam("sort", value === "title" ? "" : value)}
          />
          <div className="relative w-full sm:ml-auto sm:w-72">
            <Search
              size={16}
              className="pointer-events-none absolute top-1/2 left-3 -translate-y-1/2 text-fg-subtle"
              aria-hidden
            />
            <Input
              type="search"
              className="pl-9"
              aria-label={t("games-search")}
              placeholder={t("games-search")}
              value={query}
              onChange={(event) => setQuery(event.target.value)}
            />
          </div>
        </div>
      </header>

      {games.isPending && (
        <div className={GRID}>
          {Array.from({ length: SKELETON_CARDS }, (_, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
            <Skeleton key={index} className="aspect-2/3" />
          ))}
        </div>
      )}
      {games.isError && (
        <ErrorState
          title={t("games-error")}
          message={errorMessage(games.error)}
          action={<Button onClick={() => void games.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {games.isSuccess && games.data.length === 0 && (
        <EmptyState icon={Gamepad2} title={t("games-empty")} description={t("games-empty-help")} />
      )}
      {games.isSuccess && games.data.length > 0 && visible.length === 0 && (
        <EmptyState
          icon={filter === "unrecognised" && !needle ? CircleCheck : Search}
          title={t(
            filter === "unrecognised" && !needle && platform === ""
              ? metadata.isPending
                ? "metadata-loading"
                : metadata.isError
                  ? "metadata-error"
                  : "games-all-recognised"
              : "games-no-match",
          )}
        />
      )}
      {filter === "unrecognised" &&
        (metadata.data?.unrecognised ?? 0) > unrecognisedGames.length && (
          <p className="text-fg-muted">
            {t("games-unrecognised-first", { count: unrecognisedGames.length })}
          </p>
        )}
      {visible.length > 0 && (
        // A new grid per filter, which fades in; typing only narrows it, in place.
        <ul key={`${filter} ${platform} ${sort}`} className={`fade-in ${GRID}`}>
          {visible.map((game) => (
            <GameCard key={game.id} game={game} onEdit={() => setEditingId(game.id)} />
          ))}
        </ul>
      )}
      {editing && (
        <GameEditor
          key={editing.id}
          game={editing}
          onClose={() => setEditingId(null)}
          onDelete={() => {
            setEditingId(null);
            setDeletingId(editing.id);
          }}
        />
      )}
      {deleting && <DeleteBuildDialog game={deleting} onClose={() => setDeletingId(null)} />}
      <Tools />
      <SystemFiles />
    </>
  );
}

/** What the tools folder holds, besides system files. */
function Tools() {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const tools = useQuery({ queryKey: keys.tools, queryFn: api.tools });
  return (
    <section aria-labelledby="tools-heading" className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <h2 id="tools-heading" className="text-lg font-semibold">
          {t("tools-title")}
        </h2>
        <p className="text-fg-muted">{t("tools-help")}</p>
      </div>
      {tools.isPending && <Skeleton className="h-14" />}
      {tools.isError && (
        <ErrorState
          title={t("tools-error")}
          message={errorMessage(tools.error)}
          action={<Button onClick={() => void tools.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {tools.isSuccess && tools.data.length === 0 && (
        <EmptyState icon={Wrench} title={t("tools-empty")} />
      )}
      {tools.isSuccess && tools.data.length > 0 && (
        <ul className="fade-in flex flex-col divide-y divide-border rounded-lg border border-border bg-surface">
          {tools.data.map((tool) => (
            <li key={tool.id} className="flex items-center gap-4 px-4 py-3">
              <Wrench size={20} aria-hidden className="shrink-0 text-fg-muted" />
              <span className="min-w-0 flex-1 truncate font-semibold">{tool.name}</span>
              <span className="text-fg-muted tabular-nums">
                {formatBytes(tool.size_bytes, locale)}
              </span>
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

/** Keys, firmware and BIOS the scans found under each platform's system folder. */
function SystemFiles() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const files = useQuery({ queryKey: keys.systemFiles, queryFn: api.systemFiles });

  return (
    <section aria-labelledby="system-files-heading" className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <h2 id="system-files-heading" className="text-lg font-semibold">
          {t("system-files-title")}
        </h2>
        <p className="text-fg-muted">{t("system-files-help")}</p>
      </div>
      {files.isPending && <Skeleton className="h-14" />}
      {files.isError && (
        <ErrorState
          title={t("system-files-error")}
          message={errorMessage(files.error)}
          action={<Button onClick={() => void files.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {files.isSuccess && files.data.length === 0 && (
        <EmptyState icon={Cpu} title={t("system-files-empty")} />
      )}
      {files.isSuccess && files.data.length > 0 && (
        <ul className="fade-in flex flex-col divide-y divide-border rounded-lg border border-border bg-surface">
          {files.data.map((file) => (
            <SystemFileRow key={file.id} file={file} />
          ))}
        </ul>
      )}
    </section>
  );
}

function SystemFileRow({ file }: { file: AdminSystemFile }) {
  const { t, locale } = useI18n();
  return (
    <li className="flex items-center gap-4 px-4 py-3">
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-semibold">{t(`system-kind-${file.kind}`)}</span>
        <span className="truncate text-fg-muted">
          {t("system-files-count", { count: file.file_count })} ·{" "}
          {formatBytes(file.size_bytes, locale)}
        </span>
        <span className="truncate font-mono text-fg-subtle text-xs">{file.location}</span>
      </div>
      {file.is_missing ? (
        <Badge tone="danger" icon={TriangleAlert}>
          {t("games-filter-missing")}
        </Badge>
      ) : file.is_hashed ? (
        <Badge tone="success" icon={CircleCheck}>
          {t("system-files-shared")}
        </Badge>
      ) : (
        <Badge tone="info" icon={LoaderCircle}>
          {t("system-files-hashing")}
        </Badge>
      )}
    </li>
  );
}

/** One build: its cover, or its name in place of one. Opens the editor. */
function GameCard({ game, onEdit }: { game: AdminGame; onEdit: () => void }) {
  const { t, locale } = useI18n();
  const [isBroken, setIsBroken] = useState(false);
  const isHashing = game.hashed_count < game.file_count;
  const hasCover = game.art.has_cover && !isBroken;
  return (
    <li>
      <button
        type="button"
        onClick={onEdit}
        aria-label={t("game-edit-label", { title: game.title })}
        className="group flex w-full flex-col gap-2 rounded-lg text-left"
      >
        <span className="relative flex aspect-2/3 w-full items-center justify-center overflow-hidden rounded-lg border border-border bg-surface transition-colors group-hover:border-accent">
          {hasCover ? (
            <img
              src={gameArtUrl(game, "cover")}
              alt=""
              loading="lazy"
              decoding="async"
              onError={() => setIsBroken(true)}
              className={`size-full object-cover ${game.is_missing ? "opacity-40" : ""}`}
            />
          ) : (
            <span className="flex flex-col items-center gap-3 p-4 text-center text-fg-muted">
              <Gamepad2 size={32} aria-hidden />
              <span className="line-clamp-4 break-words font-semibold">{game.title}</span>
            </span>
          )}
          <span className="absolute inset-x-2 bottom-2 flex flex-wrap gap-1 [&>*]:bg-surface">
            <CardBadges game={game} />
          </span>
        </span>
        <span className="flex min-w-0 flex-col">
          <span className="truncate font-semibold">{game.title}</span>
          <span className="truncate text-fg-muted text-sm">
            {t(`platform-${game.platform}`)}
            {game.version ? ` · ${game.version}` : ""}
          </span>
          <span className="truncate text-fg-subtle text-sm tabular-nums">
            {isHashing
              ? t("game-hashing", { done: game.hashed_count, total: game.file_count })
              : formatBytes(game.size_bytes, locale)}
          </span>
        </span>
      </button>
    </li>
  );
}

/** Only what needs attention: an available game has no badge. */
function CardBadges({ game }: { game: AdminGame }) {
  const { t } = useI18n();
  return (
    <>
      {game.is_missing ? (
        <Badge tone="danger" icon={TriangleAlert}>
          {t("game-missing")}
        </Badge>
      ) : (
        game.status === "review" && (
          <Badge tone="warning" icon={TriangleAlert}>
            {game.platform === "pc" && !game.executable
              ? t("game-needs-executable")
              : t("game-review")}
          </Badge>
        )
      )}
      {game.build_count > 1 &&
        (game.is_current_build ? (
          <Badge tone="info" icon={Layers}>
            {t("build-current")}
          </Badge>
        ) : (
          <Badge icon={History}>{t("build-previous")}</Badge>
        ))}
    </>
  );
}

/** Deletes a previous build's files from the Depot's storage, after asking. */
function DeleteBuildDialog({ game, onClose }: { game: AdminGame; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const remove = useMutation({
    mutationFn: () => api.deleteBuild(game.id),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: keys.games });
      onClose();
    },
  });
  return (
    <Dialog
      isOpen
      title={t("delete-build-title", { title: game.title, version: game.version ?? "" })}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" data-autofocus onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            variant="danger"
            icon={Trash2}
            isLoading={remove.isPending}
            onClick={() => remove.mutate()}
          >
            {t("action-delete")}
          </Button>
        </>
      }
    >
      <p>{t("delete-build-description")}</p>
      <p className="mt-2 truncate font-mono text-fg-subtle text-xs">{game.location}</p>
      {remove.isError && (
        <p role="alert" className="reveal-in mt-4 text-danger">
          {errorMessage(remove.error)}
        </p>
      )}
    </Dialog>
  );
}

/** Splits arguments on spaces, keeping quoted values together. */
function splitArguments(text: string): string[] {
  const parts = text.match(/"[^"]*"|\S+/g) ?? [];
  return parts.map((part) => part.replace(/^"(.*)"$/, "$1"));
}

function joinArguments(values: string[]): string {
  return values.map((value) => (/\s/.test(value) ? `"${value}"` : value)).join(" ");
}

function GameEditor({
  game,
  onClose,
  onDelete,
}: {
  game: AdminGame;
  onClose: () => void;
  onDelete: () => void;
}) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const [title, setTitle] = useState(game.title);
  const [version, setVersion] = useState(game.version ?? "");
  const [executable, setExecutable] = useState(game.executable ?? "");
  const [argumentText, setArgumentText] = useState(joinArguments(game.arguments));
  const [isCorrecting, setIsCorrecting] = useState(false);
  const isPc = game.platform === "pc";
  const candidates = useQuery({
    queryKey: keys.executables(game.id),
    queryFn: () => api.executables(game.id),
    enabled: isPc,
  });
  const save = useMutation({
    mutationFn: (change: Partial<UpdateGameRequest>) => api.updateGame(game.id, change),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: keys.games });
      void client.invalidateQueries({ queryKey: keys.dashboard });
      onClose();
    },
  });
  const clearSetup = useMutation({
    mutationFn: () => api.updateGame(game.id, { setup: { steps: [] } }),
    onSuccess: () => void client.invalidateQueries({ queryKey: keys.games }),
  });

  const change = (): Partial<UpdateGameRequest> => ({
    title: title.trim(),
    version: version.trim(),
    ...(isPc ? { executable: executable, arguments: splitArguments(argumentText) } : {}),
  });
  const canApprove = !isPc || executable !== "";

  return (
    <>
      <Dialog
        isOpen
        size="lg"
        title={t("game-edit-title")}
        closeLabel={t("action-close")}
        onClose={onClose}
        footer={
          <>
            {game.build_count > 1 && !game.is_current_build && (
              <Button variant="danger" icon={Trash2} className="mr-auto" onClick={onDelete}>
                {t("action-delete")}
              </Button>
            )}
            <Button variant="ghost" onClick={onClose}>
              {t("action-cancel")}
            </Button>
            <Button isLoading={save.isPending} onClick={() => save.mutate(change())}>
              {t("action-save")}
            </Button>
            {game.status === "review" && (
              <Button
                icon={CircleCheck}
                data-autofocus
                disabled={!canApprove}
                isLoading={save.isPending}
                onClick={() => save.mutate({ ...change(), status: "ready" })}
              >
                {t("action-approve")}
              </Button>
            )}
          </>
        }
      >
        <div className="flex flex-col gap-4">
          {game.art.has_hero && (
            <img
              src={gameArtUrl(game, "hero")}
              alt=""
              className="fade-in aspect-3/1 w-full rounded-md object-cover"
            />
          )}
          <GameAbout game={game} onCorrect={() => setIsCorrecting(true)} />
          <p className="break-all font-mono text-xs text-fg-muted">{game.location}</p>
          <Field label={t("field-title")}>
            {(id) => (
              <Input id={id} value={title} onChange={(event) => setTitle(event.target.value)} />
            )}
          </Field>
          <Field label={t("field-version")}>
            {(id) => (
              <Input id={id} value={version} onChange={(event) => setVersion(event.target.value)} />
            )}
          </Field>
          {isPc && (
            <>
              <Field label={t("field-executable")} description={t("field-executable-help")}>
                {(id) => (
                  <ExecutablePicker
                    id={id}
                    value={executable}
                    onChange={setExecutable}
                    candidates={candidates.data}
                    isLoading={candidates.isPending}
                    error={candidates.isError ? errorMessage(candidates.error) : null}
                    formatSize={(bytes) => formatBytes(bytes, locale)}
                  />
                )}
              </Field>
              <Field label={t("field-arguments")} description={t("field-arguments-help")}>
                {(id) => (
                  <Input
                    id={id}
                    value={argumentText}
                    onChange={(event) => setArgumentText(event.target.value)}
                  />
                )}
              </Field>
              <div className="flex flex-col gap-2">
                <span className="font-semibold">{t("field-setup")}</span>
                {game.setup && game.setup.steps.length > 0 ? (
                  <>
                    <ol className="flex flex-col gap-1 text-fg-muted">
                      {game.setup.steps.map((step, index) => (
                        // biome-ignore lint/suspicious/noArrayIndexKey: steps have no id; order is the identity
                        <li key={index}>
                          {index + 1}.{" "}
                          {step.kind === "winetricks"
                            ? t("setup-winetricks", { verbs: step.verbs.join(" ") })
                            : step.label}
                        </li>
                      ))}
                    </ol>
                    <Button
                      size="sm"
                      variant="danger"
                      className="self-start"
                      isLoading={clearSetup.isPending}
                      onClick={() => clearSetup.mutate()}
                    >
                      {t("action-clear-setup")}
                    </Button>
                  </>
                ) : (
                  <p className="fade-in text-fg-muted">{t("setup-none")}</p>
                )}
              </div>
            </>
          )}
          {(save.isError || clearSetup.isError) && (
            <p role="alert" className="reveal-in text-danger">
              {errorMessage(save.error ?? clearSetup.error)}
            </p>
          )}
        </div>
      </Dialog>
      {isCorrecting && <WrongGameDialog game={game} onClose={() => setIsCorrecting(false)} />}
    </>
  );
}

type ExecutablePickerProps = {
  id: string;
  value: string;
  onChange: (value: string) => void;
  candidates: ExecutableCandidate[] | undefined;
  isLoading: boolean;
  error: string | null;
  formatSize: (bytes: number) => string;
};

function ExecutablePicker({
  id,
  value,
  onChange,
  candidates,
  isLoading,
  error,
  formatSize,
}: ExecutablePickerProps) {
  const { t } = useI18n();
  if (isLoading) return <Skeleton className="h-10" />;
  if (error) return <p className="fade-in text-danger">{error}</p>;
  if (!candidates || candidates.length === 0) {
    return <p className="fade-in text-fg-muted">{t("executables-none")}</p>;
  }
  const options = [
    { value: "", label: t("executable-unset") },
    ...candidates.map((candidate, index) => ({
      value: candidate.path,
      label:
        index === 0
          ? t("executable-suggested", {
              path: candidate.path,
              size: formatSize(candidate.size_bytes),
            })
          : `${candidate.path} (${formatSize(candidate.size_bytes)})`,
    })),
  ];
  // Keep a value set by hand that the scan no longer lists.
  if (value && !candidates.some((candidate) => candidate.path === value)) {
    options.push({ value, label: value });
  }
  return <Select className="fade-in" id={id} options={options} value={value} onChange={onChange} />;
}
