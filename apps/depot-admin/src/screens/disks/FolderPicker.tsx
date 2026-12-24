import type { FolderListing } from "@patina/bindings/FolderListing";
import type { FolderUse } from "@patina/bindings/FolderUse";
import type { ShareFolder } from "@patina/bindings/ShareFolder";
import { Badge, Button, Dialog, EmptyState, ErrorState, Skeleton } from "@patina/ui";
import { useMutation, useQuery } from "@tanstack/react-query";
import { ChevronRight, CornerLeftUp, Folder, FolderCheck, Lock, Search } from "lucide-react";
import { type KeyboardEvent, type ReactNode, useEffect, useId, useRef, useState } from "react";
import { type Translate, useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { formatBytes } from "../../lib/format";
import { keys, useErrorMessage } from "../../lib/queries";
import { SearchInput } from "./SearchInput";

const SKELETON_ROWS = 5;

function labelOf(use: FolderUse, t: Translate): string {
  return use.kind === "disk"
    ? t("folder-use-disk", { name: use.name })
    : t(`folder-use-${use.kind}`);
}

type FolderPickerProps = {
  title: string;
  help: string;
  /** The verb of the choice, such as "Add this folder". */
  action: string;
  /** Never above this folder, relative to the shares tree. */
  top?: string;
  /** Why the folder shown cannot be chosen, or null when it can. */
  refusal: (listing: FolderListing) => string | null;
  /** What to know about the folder shown before choosing it. */
  notes?: (listing: FolderListing) => ReactNode;
  /** Shown with a refused choice. */
  onRefused?: (error: unknown) => ReactNode;
  /** The picker closes once it settles, and shows why when it fails. */
  onChoose: (folder: ShareFolder) => Promise<unknown> | undefined;
  onClose: () => void;
};

/** Browses the shares tree one level at a time. Folder names only. */
export function FolderPicker({
  title,
  help,
  action,
  top = "",
  refusal,
  notes,
  onRefused,
  onChoose,
  onClose,
}: FolderPickerProps) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const [path, setPath] = useState(top);
  const [search, setSearch] = useState("");
  const listing = useQuery({
    queryKey: keys.folders(path),
    queryFn: () => api.folders(path),
    // A share that sleeps is woken by the owner's own try, not by several.
    retry: false,
  });
  const choose = useMutation({
    mutationFn: async (folder: ShareFolder) => onChoose(folder),
    onSuccess: onClose,
  });
  const placeRef = useRef<HTMLParagraphElement>(null);
  const placeId = useId();
  const hasMoved = useRef(false);

  // The pressed row is gone once a folder opens: keep the keyboard in the dialog.
  // biome-ignore lint/correctness/useExhaustiveDependencies: each folder opened moves the focus
  useEffect(() => {
    if (hasMoved.current) placeRef.current?.focus();
  }, [path]);

  const open = (next: string) => {
    hasMoved.current = true;
    setPath(next);
    setSearch("");
    choose.reset();
  };
  const canGoUp = path !== top;
  const goUp = () => {
    const parent = path.slice(0, Math.max(0, path.lastIndexOf("/")));
    open(parent.length < top.length ? top : parent);
  };

  const below = path.slice(top.length).split("/").filter(Boolean);
  const crumbs = [
    { name: top === "" ? t("folders-top") : (top.split("/").pop() ?? top), path: top },
    ...below.map((name, index) => ({
      name,
      path: [top, ...below.slice(0, index + 1)].filter(Boolean).join("/"),
    })),
  ];
  const needle = search.trim().toLocaleLowerCase();
  const folders = (listing.data?.folders ?? []).filter((folder) =>
    folder.name.toLocaleLowerCase().includes(needle),
  );
  const reason = listing.data ? refusal(listing.data) : null;

  const onKeyDown = (event: KeyboardEvent<HTMLElement>) => {
    if (event.target instanceof HTMLInputElement) return;
    if (event.key === "Backspace" && canGoUp) {
      event.preventDefault();
      goUp();
    }
  };
  const onListKeyDown = (event: KeyboardEvent<HTMLUListElement>) => {
    const step = event.key === "ArrowDown" ? 1 : event.key === "ArrowUp" ? -1 : 0;
    if (step === 0) return;
    event.preventDefault();
    const rows = [...event.currentTarget.querySelectorAll("button")];
    const index = rows.indexOf(document.activeElement as HTMLButtonElement);
    rows[Math.min(rows.length - 1, Math.max(0, index + step))]?.focus();
  };

  return (
    <Dialog
      isOpen
      size="lg"
      title={title}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            variant="accent"
            icon={FolderCheck}
            disabled={!listing.data || reason !== null}
            isLoading={choose.isPending}
            onClick={() => listing.data && choose.mutate(listing.data.folder)}
          >
            {action}
          </Button>
        </>
      }
    >
      {/* biome-ignore lint/a11y/noStaticElementInteractions: Backspace goes up, as in a file manager; there is a button too */}
      <div className="flex flex-col gap-4" onKeyDown={onKeyDown}>
        <p className="text-fg-muted">{help}</p>
        <nav aria-label={t("folders-place")}>
          <ol className="flex flex-wrap items-center gap-1">
            {crumbs.map((crumb, index) => (
              <li key={crumb.path} className="flex min-w-0 items-center gap-1">
                {index > 0 && (
                  <ChevronRight size={14} className="shrink-0 text-fg-subtle" aria-hidden />
                )}
                {crumb.path === path ? (
                  <span aria-current="page" className="break-all px-1 font-semibold">
                    {crumb.name}
                  </span>
                ) : (
                  <button
                    type="button"
                    className="break-all rounded-sm px-1 text-left text-accent hover:underline"
                    onClick={() => open(crumb.path)}
                  >
                    {crumb.name}
                  </button>
                )}
              </li>
            ))}
          </ol>
        </nav>
        <div className="flex gap-2">
          <Button icon={CornerLeftUp} disabled={!canGoUp} onClick={goUp}>
            {t("action-folder-up")}
          </Button>
          <SearchInput
            className="min-w-0 flex-1"
            label={t("folders-search")}
            value={search}
            onChange={setSearch}
          />
        </div>
        <p
          ref={placeRef}
          data-autofocus
          id={placeId}
          tabIndex={-1}
          role="status"
          className="text-fg-muted tabular-nums outline-none"
        >
          {listing.isPending
            ? t("folders-loading")
            : listing.data &&
              t(needle ? "folders-count-matching" : "folders-count", { count: folders.length })}
          {listing.data && listing.data.folder.free_bytes !== null && (
            <> {t("folders-free", { size: formatBytes(listing.data.folder.free_bytes, locale) })}</>
          )}
        </p>
        <div className="h-72 overflow-y-auto rounded-md border border-border bg-surface">
          {listing.isPending && (
            <div className="flex flex-col gap-2 p-2" aria-hidden>
              {Array.from({ length: SKELETON_ROWS }, (_, index) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
                <Skeleton key={index} className="h-10" />
              ))}
            </div>
          )}
          {listing.isError && (
            <ErrorState
              className="py-8"
              title={t("folders-error")}
              message={errorMessage(listing.error, "folders-conflict")}
              action={
                <Button isLoading={listing.isFetching} onClick={() => void listing.refetch()}>
                  {t("action-retry")}
                </Button>
              }
            />
          )}
          {listing.data && folders.length === 0 && (
            <EmptyState
              className="py-8"
              icon={needle ? Search : Folder}
              title={t(needle ? "folders-no-match" : "folders-empty")}
            />
          )}
          {folders.length > 0 && (
            <ul
              key={path}
              aria-labelledby={placeId}
              className="fade-in flex flex-col p-1"
              onKeyDown={onListKeyDown}
            >
              {folders.map((folder) => (
                <li key={folder.path}>
                  <button
                    type="button"
                    disabled={!folder.is_readable}
                    onClick={() => open(folder.path)}
                    className="flex min-h-10 w-full flex-wrap items-center gap-x-3 gap-y-1 rounded-sm px-3 py-2 text-left hover:bg-surface-hover disabled:opacity-50"
                  >
                    <Folder size={18} className="shrink-0 text-fg-muted" aria-hidden />
                    <span className="min-w-0 flex-1 break-all">{folder.name}</span>
                    {folder.used_for.map((use) => (
                      <Badge key={labelOf(use, t)} tone="info">
                        {labelOf(use, t)}
                      </Badge>
                    ))}
                    {!folder.is_readable ? (
                      <Badge icon={Lock}>{t("folders-unreadable")}</Badge>
                    ) : (
                      !folder.is_writable && <Badge icon={Lock}>{t("disk-read-only")}</Badge>
                    )}
                    <ChevronRight size={16} className="shrink-0 text-fg-subtle" aria-hidden />
                  </button>
                </li>
              ))}
            </ul>
          )}
        </div>
        {listing.data?.is_truncated && <p className="text-fg-muted">{t("folders-truncated")}</p>}
        {listing.data &&
          (reason !== null ? <p className="fade-in">{reason}</p> : notes?.(listing.data))}
        {choose.isError && (
          <div className="reveal-in flex flex-col gap-3">
            <p role="alert" className="text-danger">
              {errorMessage(choose.error, "add-disk-conflict")}
            </p>
            {onRefused?.(choose.error)}
          </div>
        )}
      </div>
    </Dialog>
  );
}
