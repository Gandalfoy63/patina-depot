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
  MotionList,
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
  Pencil,
  Search,
  Trash2,
  TriangleAlert,
} from "lucide-react";
import { useState } from "react";
import { useSearchParams } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatBytes } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

type Filter = "all" | "review" | "ready" | "missing";
const FILTERS: Filter[] = ["all", "review", "ready", "missing"];
const SKELETON_ROWS = 6;

function matchesFilter(game: AdminGame, filter: Filter): boolean {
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

  const setFilter = (next: Filter) =>
    setParams(next === "all" ? {} : { status: next }, { replace: true });
  const needle = query.trim().toLocaleLowerCase();
  const visible = (games.data ?? []).filter(
    (game) => matchesFilter(game, filter) && game.title.toLocaleLowerCase().includes(needle),
  );
  const editing = games.data?.find((game) => game.id === editingId) ?? null;
  const deleting = games.data?.find((game) => game.id === deletingId) ?? null;

  return (
    <>
      <header className="flex flex-col gap-4">
        <h1 className="text-2xl font-semibold">{t("nav-games")}</h1>
        <div className="flex items-center gap-4">
          <Tabs
            label={t("games-filter-label")}
            selected={filter}
            onSelect={setFilter}
            tabs={FILTERS.map((value) => ({
              id: value,
              label: t(`games-filter-${value}`),
            }))}
          />
          <div className="relative ml-auto w-72">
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
        <div className="flex flex-col gap-2">
          {Array.from({ length: SKELETON_ROWS }, (_, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
            <Skeleton key={index} className="h-14" />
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
        <EmptyState icon={Search} title={t("games-no-match")} />
      )}
      {visible.length > 0 && (
        // A new list per filter, which rises in; typing only narrows it, in place.
        <MotionList
          key={filter}
          as="ul"
          items={visible}
          itemKey={(game) => game.id}
          scope={needle}
          className="flex flex-col divide-y divide-border rounded-lg border border-border bg-surface"
        >
          {(game) => (
            <GameRow
              game={game}
              onEdit={() => setEditingId(game.id)}
              onDelete={() => setDeletingId(game.id)}
            />
          )}
        </MotionList>
      )}
      {editing && <GameEditor key={editing.id} game={editing} onClose={() => setEditingId(null)} />}
      {deleting && <DeleteBuildDialog game={deleting} onClose={() => setDeletingId(null)} />}
      <SystemFiles />
    </>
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

function GameRow({
  game,
  onEdit,
  onDelete,
}: {
  game: AdminGame;
  onEdit: () => void;
  onDelete: () => void;
}) {
  const { t, locale } = useI18n();
  const isHashing = game.hashed_count < game.file_count;
  const isPreviousBuild = game.build_count > 1 && !game.is_current_build;
  return (
    <li className="flex items-center gap-4 px-4 py-3">
      <div className="flex min-w-0 flex-1 flex-col">
        <span className="truncate font-semibold">{game.title}</span>
        <span className="truncate text-fg-muted">
          {t(`platform-${game.platform}`)}
          {game.version ? ` · ${game.version}` : ""} · {formatBytes(game.size_bytes, locale)}
          {isHashing
            ? ` · ${t("game-hashing", { done: game.hashed_count, total: game.file_count })}`
            : ""}
        </span>
      </div>
      {game.is_missing ? (
        <Badge tone="danger" icon={TriangleAlert}>
          {t("game-missing")}
        </Badge>
      ) : game.status === "review" ? (
        <Badge tone="warning" icon={TriangleAlert}>
          {game.platform === "pc" && !game.executable
            ? t("game-needs-executable")
            : t("game-review")}
        </Badge>
      ) : (
        <Badge tone="success" icon={CircleCheck}>
          {t("game-ready")}
        </Badge>
      )}
      {game.build_count > 1 &&
        (game.is_current_build ? (
          <Badge tone="info" icon={Layers}>
            {t("build-current")}
          </Badge>
        ) : (
          <Badge icon={History}>{t("build-previous")}</Badge>
        ))}
      {isPreviousBuild && (
        <Button size="sm" variant="ghost" icon={Trash2} onClick={onDelete}>
          {t("action-delete")}
        </Button>
      )}
      <Button size="sm" icon={Pencil} onClick={onEdit}>
        {t("action-edit")}
      </Button>
    </li>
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

function GameEditor({ game, onClose }: { game: AdminGame; onClose: () => void }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const [title, setTitle] = useState(game.title);
  const [version, setVersion] = useState(game.version ?? "");
  const [executable, setExecutable] = useState(game.executable ?? "");
  const [argumentText, setArgumentText] = useState(joinArguments(game.arguments));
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
    <Dialog
      isOpen
      size="lg"
      title={t("game-edit-title")}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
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
        <p className="font-mono text-xs text-fg-muted">{game.location}</p>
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
