import type { DiskFolderCount } from "@patina/bindings/DiskFolderCount";
import type { DiskItem } from "@patina/bindings/DiskItem";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { Button, ErrorState, Skeleton } from "@patina/ui";
import type { useInfiniteQuery } from "@tanstack/react-query";
import { type ReactNode, useDeferredValue, useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { useErrorMessage } from "../../lib/queries";
import { type StatusKind, useDiskItems } from "./disk";
import { SearchInput } from "./SearchInput";

/** Under this many, a search field is only in the way. */
export const SEARCH_FROM = 10;

/** What a list knows beyond the items it shows. */
export type Whole = {
  /** How many there are in each folder, also on pages not loaded. */
  folders: DiskFolderCount[];
  /** Loads every page. Resolves to all the items, or null when a page failed. */
  loadAll: () => Promise<DiskItem[] | null>;
};

/** One disk's items with one status: search, pages, and every state of the list. */
export function ItemList({
  disk,
  status,
  count,
  children,
}: {
  disk: ImportDisk;
  status: StatusKind;
  /** How many there are. */
  count: number;
  children: (items: DiskItem[], whole: Whole) => ReactNode;
}) {
  const { t } = useI18n();
  const [search, setSearch] = useState("");
  // A look or an import can change what is said of an item, and not how many there are.
  const refreshOn = [count, disk.counts.imported, disk.activity.kind, disk.scanned_at].join("/");
  const query = useDiskItems(disk.name, status, useDeferredValue(search.trim()), refreshOn);
  const items = query.data?.pages.flatMap((page) => page.items) ?? [];
  const loadAll = async () => {
    let last = await query.fetchNextPage();
    while (last.hasNextPage && !last.isError) last = await last.fetchNextPage();
    return last.isError ? null : (last.data?.pages.flatMap((page) => page.items) ?? null);
  };
  const folders = query.data?.pages.at(-1)?.folders ?? [];
  return (
    <div className="flex flex-col gap-3">
      {(count >= SEARCH_FROM || search !== "") && (
        <SearchInput
          className="w-full max-w-sm"
          label={t("disk-items-search")}
          value={search}
          onChange={setSearch}
        />
      )}
      <PagedList query={query} isEmpty={items.length === 0}>
        {children(items, { folders, loadAll })}
      </PagedList>
    </div>
  );
}

type Paged = Pick<
  ReturnType<typeof useInfiniteQuery>,
  | "isPending"
  | "error"
  | "isFetching"
  | "refetch"
  | "hasNextPage"
  | "isFetchingNextPage"
  | "fetchNextPage"
>;

/** Loading, failed, empty, or the list with a button for the next page. */
export function PagedList({
  query,
  isEmpty,
  children,
}: {
  query: Paged;
  isEmpty: boolean;
  children: ReactNode;
}) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  if (query.isPending) return <Skeleton className="h-32" />;
  if (query.error && isEmpty) {
    return (
      <ErrorState
        className="py-8"
        title={t("disk-items-error")}
        message={errorMessage(query.error)}
        action={
          <Button isLoading={query.isFetching} onClick={() => void query.refetch()}>
            {t("action-retry")}
          </Button>
        }
      />
    );
  }
  return (
    <>
      {isEmpty ? <p className="fade-in text-fg-muted">{t("disk-items-none")}</p> : children}
      {query.error && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(query.error)}
        </p>
      )}
      {query.hasNextPage && (
        <Button
          className="self-center"
          isLoading={query.isFetchingNextPage}
          onClick={() => void query.fetchNextPage()}
        >
          {t("action-show-more")}
        </Button>
      )}
    </>
  );
}
