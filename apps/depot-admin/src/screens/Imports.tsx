import type { ImportInbox } from "@patina/bindings/ImportInbox";
import type { ImportItem } from "@patina/bindings/ImportItem";
import type { Platform } from "@patina/bindings/Platform";
import type { SystemFileKind } from "@patina/bindings/SystemFileKind";
import {
  Badge,
  Button,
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
  Archive,
  BadgeCheck,
  CircleAlert,
  Download,
  FileBox,
  Folder,
  FolderInput,
  LoaderCircle,
  Trash2,
  Upload as UploadIcon,
  X,
} from "lucide-react";
import { useRef, useState } from "react";
import { Link } from "react-router";
import { useI18n } from "../i18n/I18n";
import { ApiError, api, type Upload, uploadFile } from "../lib/api";
import { formatBytes } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const SKELETON_ROWS = 3;
const IMPORTING_REFRESH_MS = 2_000;
/** The Depot looks in its folders by itself: the page follows. */
const WAITING_REFRESH_MS = 20_000;

type UploadRow = {
  id: number;
  name: string;
  totalBytes: number;
  sentBytes: number;
  upload: Upload | null;
  error: unknown;
};

export function Imports() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const inbox = useQuery({
    queryKey: keys.imports,
    queryFn: api.imports,
    refetchInterval: (query) =>
      query.state.data?.items.some((item) => item.state.kind === "importing")
        ? IMPORTING_REFRESH_MS
        : WAITING_REFRESH_MS,
  });
  const [choosing, setChoosing] = useState<ImportItem | null>(null);
  const inboxHeading = useRef<HTMLHeadingElement>(null);
  // An imported or deleted item takes its buttons with it: keep keyboard
  // focus in the inbox instead of dropping it to the start of the page.
  const focusInbox = () => requestAnimationFrame(() => inboxHeading.current?.focus());

  return (
    <>
      <header>
        <h1 className="text-2xl font-semibold">{t("nav-imports")}</h1>
        <p className="text-fg-muted">{t("imports-description")}</p>
      </header>
      {inbox.isPending && (
        <div className="flex flex-col gap-2">
          {Array.from({ length: SKELETON_ROWS }, (_, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
            <Skeleton key={index} className="h-16" />
          ))}
        </div>
      )}
      {inbox.isError && (
        <ErrorState
          title={t("imports-error")}
          message={errorMessage(inbox.error)}
          action={<Button onClick={() => void inbox.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {inbox.isSuccess && !inbox.data.is_enabled && (
        <EmptyState
          icon={FolderInput}
          title={t("imports-off-title")}
          description={t("imports-off-body")}
          action={
            <Link to="/settings/imports" className="rounded-sm text-accent hover:underline">
              {t("imports-choose-folder")}
            </Link>
          }
        />
      )}
      {inbox.isSuccess && inbox.data.is_enabled && (
        <>
          <Uploads maxBytes={inbox.data.max_bytes} />
          <section aria-labelledby="inbox-title" className="flex flex-col gap-2">
            <h2
              id="inbox-title"
              ref={inboxHeading}
              tabIndex={-1}
              className="text-lg font-semibold outline-none"
            >
              {t("imports-inbox")}
            </h2>
            <p className="text-fg-muted">
              {t(
                inbox.data.has_finished_folder
                  ? "imports-inbox-help-finished"
                  : "imports-inbox-help",
              )}
            </p>
            <MotionList
              as="ul"
              items={inbox.data.items}
              itemKey={(item) => `${item.origin}/${item.name}`}
              className="flex flex-col gap-2"
              empty={<EmptyState icon={FileBox} title={t("imports-empty")} />}
            >
              {(item) => (
                <InboxRow item={item} onImport={() => setChoosing(item)} onRemoved={focusInbox} />
              )}
            </MotionList>
          </section>
          {choosing && (
            <ImportDialog
              item={choosing}
              platforms={inbox.data.platforms}
              systemKinds={inbox.data.system_kinds}
              hasTools={inbox.data.has_tools_folder}
              onClose={() => setChoosing(null)}
              onImported={() => {
                setChoosing(null);
                focusInbox();
              }}
            />
          )}
        </>
      )}
    </>
  );
}

function Uploads({ maxBytes }: { maxBytes: number }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const inputRef = useRef<HTMLInputElement>(null);
  const nextId = useRef(0);
  const [rows, setRows] = useState<UploadRow[]>([]);

  const update = (id: number, change: Partial<UploadRow>) =>
    setRows((current) => current.map((row) => (row.id === id ? { ...row, ...change } : row)));

  const start = (files: FileList) => {
    for (const file of Array.from(files)) {
      const id = nextId.current++;
      if (file.size > maxBytes) {
        const tooLarge = new ApiError(
          "invalid_input",
          t("imports-too-large", { size: formatBytes(maxBytes, locale) }),
          null,
        );
        setRows((current) => [
          ...current,
          {
            id,
            name: file.name,
            totalBytes: file.size,
            sentBytes: 0,
            upload: null,
            error: tooLarge,
          },
        ]);
        continue;
      }
      const upload = uploadFile(file, (sentBytes) => update(id, { sentBytes }));
      setRows((current) => [
        ...current,
        { id, name: file.name, totalBytes: file.size, sentBytes: 0, upload, error: null },
      ]);
      upload.done
        .then(() => {
          setRows((current) => current.filter((row) => row.id !== id));
          void client.invalidateQueries({ queryKey: keys.imports });
        })
        .catch((error: unknown) => update(id, { upload: null, error }));
    }
  };

  const dismiss = (row: UploadRow) => {
    row.upload?.cancel();
    setRows((current) => current.filter((other) => other.id !== row.id));
  };

  return (
    <section aria-labelledby="upload-title" className="flex flex-col gap-3">
      <div className="flex items-center gap-4">
        <div className="flex-1">
          <h2 id="upload-title" className="text-lg font-semibold">
            {t("imports-upload")}
          </h2>
          <p className="text-fg-muted">
            {t("imports-upload-help", { size: formatBytes(maxBytes, locale) })}
          </p>
        </div>
        <input
          ref={inputRef}
          type="file"
          multiple
          className="sr-only"
          tabIndex={-1}
          aria-hidden
          onChange={(event) => {
            if (event.target.files) start(event.target.files);
            event.target.value = "";
          }}
        />
        <Button icon={UploadIcon} onClick={() => inputRef.current?.click()}>
          {t("action-upload")}
        </Button>
      </div>
      <MotionList as="ul" items={rows} itemKey={(row) => row.id} className="flex flex-col gap-2">
        {(row) => (
          <li className="flex items-center gap-4 rounded-md border border-border bg-surface px-4 py-3">
            <div className="flex min-w-0 flex-1 flex-col gap-2">
              <div className="flex items-center gap-2">
                <span className="truncate font-semibold">{row.name}</span>
                <span className="ml-auto text-fg-muted tabular-nums">
                  {formatBytes(row.sentBytes, locale)} / {formatBytes(row.totalBytes, locale)}
                </span>
              </div>
              {row.error ? (
                <p role="alert" className="reveal-in flex items-center gap-2 text-danger">
                  <CircleAlert size={16} aria-hidden />
                  {errorMessage(row.error)}
                </p>
              ) : (
                <Progress
                  value={row.totalBytes === 0 ? 1 : row.sentBytes / row.totalBytes}
                  label={t("imports-uploading", { name: row.name })}
                />
              )}
            </div>
            <Button variant="ghost" icon={X} onClick={() => dismiss(row)}>
              {row.error ? t("action-dismiss") : t("action-cancel")}
            </Button>
          </li>
        )}
      </MotionList>
    </section>
  );
}

function InboxRow({
  item,
  onImport,
  onRemoved,
}: {
  item: ImportItem;
  onImport: () => void;
  onRemoved: () => void;
}) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const remove = useMutation({
    mutationFn: () => api.deleteImport(item.name),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: keys.dashboard });
      onRemoved();
      // Busy until the inbox is up to date and the row leaves.
      return client.invalidateQueries({ queryKey: keys.imports });
    },
  });
  const Icon = item.is_folder ? Folder : item.is_archive ? Archive : FileBox;
  const isImporting = item.state.kind === "importing";
  const guess = item.guess.platform
    ? t(`platform-${item.guess.platform}`)
    : t("imports-platform-unknown");

  return (
    <li className="flex flex-col gap-2 rounded-md border border-border bg-surface px-4 py-3">
      <div className="flex items-center gap-4">
        <Icon size={20} aria-hidden className="shrink-0 text-fg-muted" />
        <div className="flex min-w-0 flex-1 flex-col">
          <span className="truncate font-semibold">{item.name}</span>
          <span className="text-fg-muted">
            {isImporting
              ? t("imports-importing")
              : item.guess.system_kind
                ? t("imports-guess-system", {
                    kind: t(`system-kind-${item.guess.system_kind}`),
                    size: formatBytes(item.size_bytes, locale),
                  })
                : t("imports-guess", {
                    title: item.guess.version
                      ? `${item.guess.title} ${item.guess.version}`
                      : item.guess.title,
                    platform: guess,
                    size: formatBytes(item.size_bytes, locale),
                  })}
          </span>
        </div>
        {isImporting ? (
          <Badge
            tone="info"
            className="land-in"
            leading={<LoaderCircle size={12} className="animate-spin" aria-hidden />}
          >
            {t("imports-importing-badge")}
          </Badge>
        ) : (
          <>
            {item.guess.is_verified && (
              <Badge tone="success" icon={BadgeCheck}>
                {t("imports-verified-badge")}
              </Badge>
            )}
            {item.state.kind === "failed" && (
              <Badge tone="danger" icon={CircleAlert} className="land-in">
                {t("imports-failed-badge")}
              </Badge>
            )}
            {item.origin === "finished" ? (
              <Badge icon={Download}>{t("imports-finished-badge")}</Badge>
            ) : (
              <Button
                variant="ghost"
                icon={Trash2}
                isLoading={remove.isPending}
                onClick={() => remove.mutate()}
              >
                {t("action-delete")}
              </Button>
            )}
            <Button icon={FolderInput} disabled={remove.isPending} onClick={onImport}>
              {t("action-import")}
            </Button>
          </>
        )}
      </div>
      {item.state.kind === "failed" && (
        <p role="alert" className="reveal-in text-danger">
          {locale === "en" ? item.state.reason : t("imports-failed")}
        </p>
      )}
      {remove.error && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(remove.error)}
        </p>
      )}
    </li>
  );
}

/** The "What is it" value for an ordinary game. */
const GAME = "game";
const TOOL = "tool";

function ImportDialog({
  item,
  platforms,
  systemKinds,
  hasTools,
  onClose,
  onImported,
}: {
  item: ImportItem;
  platforms: ImportInbox["platforms"];
  systemKinds: ImportInbox["system_kinds"];
  hasTools: boolean;
  onClose: () => void;
  onImported: () => void;
}) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const [what, setWhat] = useState<SystemFileKind | typeof GAME | typeof TOOL>(
    item.guess.system_kind ?? GAME,
  );
  const isTool = what === TOOL;
  const systemKind = systemKinds.find((choice) => choice.kind === what);
  const [title, setTitle] = useState(item.matches[0]?.title ?? item.guess.title);
  const [version, setVersion] = useState(item.guess.version ?? "");
  const [platform, setPlatform] = useState<Platform | "">(item.guess.platform ?? "");
  const formats = platforms.find((choice) => choice.platform === platform)?.formats ?? [];
  const guessedFormat = item.guess.format ?? "";
  const [format, setFormat] = useState(formats.includes(guessedFormat) ? guessedFormat : "");
  const chosenFormat = formats.length === 1 ? (formats[0] ?? "") : format;

  const start = useMutation({
    mutationFn: () =>
      api.startImport(
        item.origin,
        item.name,
        systemKind || isTool
          ? {
              title: "",
              platform: systemKind?.platform ?? "pc",
              format: "",
              system_kind: systemKind?.kind ?? null,
              is_tool: isTool,
              version: null,
            }
          : {
              title: title.trim(),
              platform: platform as Platform,
              format: chosenFormat,
              system_kind: null,
              is_tool: false,
              version: version.trim() || null,
            },
      ),
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: keys.imports });
      onImported();
    },
  });
  const canImport =
    isTool ||
    systemKind !== undefined ||
    (title.trim() !== "" && platform !== "" && chosenFormat !== "");
  const whatOptions = [
    { value: GAME, label: t("imports-what-game") },
    ...(hasTools ? [{ value: TOOL, label: t("imports-what-tool") }] : []),
    ...systemKinds.map((choice) => ({
      value: choice.kind,
      label: t(`system-kind-${choice.kind}`),
    })),
  ];

  const platformOptions = [
    { value: "", label: t("imports-choose-platform") },
    ...platforms.map((choice) => ({
      value: choice.platform,
      label: t(`platform-${choice.platform}`),
    })),
  ];
  const formatOptions = [
    { value: "", label: t("imports-choose-format") },
    ...formats.map((value) => ({ value, label: `.${value}` })),
  ];

  return (
    <Dialog
      isOpen
      title={t(
        isTool
          ? "imports-dialog-title-tool"
          : systemKind
            ? "imports-dialog-title-system"
            : "imports-dialog-title",
      )}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            icon={FolderInput}
            disabled={!canImport}
            isLoading={start.isPending}
            onClick={() => start.mutate()}
          >
            {t("action-import")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-fg-muted">
          {t(systemKind || isTool ? "imports-dialog-help-system" : "imports-dialog-help", {
            name: item.name,
          })}
        </p>
        <Field label={t("field-import-what")}>
          {(id) => (
            <Select
              id={id}
              data-autofocus={systemKind !== undefined || undefined}
              options={whatOptions}
              value={what}
              onChange={(value) => setWhat(value as SystemFileKind | typeof GAME | typeof TOOL)}
            />
          )}
        </Field>
        {systemKind || isTool ? (
          <p className="reveal-in text-fg-muted">
            {t(isTool ? "imports-tool-help" : "imports-system-help")}
          </p>
        ) : (
          <>
            <Field label={t("field-title")}>
              {(id) => (
                <Input
                  id={id}
                  data-autofocus
                  value={title}
                  onChange={(event) => setTitle(event.target.value)}
                />
              )}
            </Field>
            {item.matches.length > 0 ? (
              <fieldset className="flex flex-wrap items-center gap-2">
                <legend className="mb-2 text-fg-muted text-sm">{t("imports-matches")}</legend>
                {item.matches.map((match) => (
                  <Button
                    key={match.title}
                    size="sm"
                    variant={match.title === title ? "accent" : "secondary"}
                    aria-pressed={match.title === title}
                    onClick={() => setTitle(match.title)}
                  >
                    {match.title}
                  </Button>
                ))}
              </fieldset>
            ) : (
              !item.guess.is_verified && (
                <p className="text-fg-muted text-sm">{t("imports-not-recognised")}</p>
              )
            )}
            <Field label={t("field-platform")}>
              {(id) => (
                <Select
                  id={id}
                  options={platformOptions}
                  value={platform}
                  onChange={(value) => {
                    setPlatform(value as Platform | "");
                    setFormat("");
                  }}
                />
              )}
            </Field>
            {formats.length > 1 && (
              <Field
                className="reveal-in"
                label={t("field-format")}
                description={t("field-format-help")}
              >
                {(id) => (
                  <Select id={id} options={formatOptions} value={format} onChange={setFormat} />
                )}
              </Field>
            )}
            <Field label={t("field-version")} description={t("imports-version-help")}>
              {(id) => (
                <Input
                  id={id}
                  value={version}
                  maxLength={64}
                  onChange={(event) => setVersion(event.target.value)}
                />
              )}
            </Field>
          </>
        )}
        {start.error && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(start.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}
