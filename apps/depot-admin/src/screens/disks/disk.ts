import type { DiskAnswer } from "@patina/bindings/DiskAnswer";
import type { DiskItem } from "@patina/bindings/DiskItem";
import type { DiskItemAnswer } from "@patina/bindings/DiskItemAnswer";
import type { DiskItemStatus } from "@patina/bindings/DiskItemStatus";
import type { DiskMode } from "@patina/bindings/DiskMode";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import type { ImportDisks } from "@patina/bindings/ImportDisks";
import type { ImportPlatform } from "@patina/bindings/ImportPlatform";
import type { ImportRequest } from "@patina/bindings/ImportRequest";
import type { Platform } from "@patina/bindings/Platform";
import { useInfiniteQuery, useQuery, useQueryClient } from "@tanstack/react-query";
import { useEffect, useRef } from "react";
import { ApiError, api } from "../../lib/api";
import { keys, useErrorMessage } from "../../lib/queries";

const BUSY_REFRESH_MS = 3_000;
/** An automatic disk starts by itself: the page follows from afar. */
const AUTOMATIC_REFRESH_MS = 60_000;

export type StatusKind = DiskItemStatus["kind"];

export function isBusy(disk: ImportDisk): boolean {
  return disk.activity.kind === "scanning" || disk.activity.kind === "importing";
}

/** Something the owner asked for has not begun yet. */
export function isAsked(disk: ImportDisk): boolean {
  return disk.is_scan_requested || disk.asked_for > 0;
}

/** Nothing left to do by itself, after at least one look. */
export function isSettled(disk: ImportDisk): boolean {
  return (
    disk.activity.kind === "idle" &&
    disk.scanned_at !== null &&
    disk.counts.ready === 0 &&
    !isAsked(disk)
  );
}

/** Between two steps a disk is idle for a moment: it is followed closely all the same. */
function isMoving(disk: ImportDisk): boolean {
  if (isBusy(disk)) return true;
  if (!disk.is_available || disk.activity.kind === "failed") return false;
  // An automatic disk that was never looked through is about to start.
  const isNext = disk.is_automatic && (disk.scanned_at === null || disk.counts.ready > 0);
  return isAsked(disk) || isNext;
}

/** A read only disk is only ever copied, whatever was chosen before. */
export function diskMode(disk: ImportDisk): DiskMode {
  return disk.is_writable || !disk.is_available ? disk.mode : "copy";
}

function refreshInterval(data: ImportDisks | undefined): number | false {
  if (data?.disks.some(isMoving)) return BUSY_REFRESH_MS;
  return data?.disks.some((disk) => disk.is_automatic) ? AUTOMATIC_REFRESH_MS : false;
}

export function useDisks({ isInBackground = false }: { isInBackground?: boolean } = {}) {
  return useQuery({
    queryKey: keys.disks,
    queryFn: api.disks,
    refetchInterval: (query) => refreshInterval(query.state.data),
    refetchIntervalInBackground: isInBackground,
  });
}

/** Runs a step whose refusal only says that there was nothing left to do. */
export async function unlessRefused(step: () => Promise<void>): Promise<void> {
  try {
    await step();
  } catch (error) {
    if (!(error instanceof ApiError && error.code === "conflict")) throw error;
  }
}

/** Gives an answer. What it names goes in next, also from a paused disk. */
export async function giveAnswer(disk: ImportDisk, itemId: number, answer: DiskAnswer) {
  await api.answerDiskItem(disk.name, itemId, answer);
}

/** The most the Depot takes in one request. */
const ANSWERS_AT_ONCE = 100;

/** Gives many answers. Returns the items that could not take theirs. */
export async function giveAnswers(
  disk: ImportDisk,
  answers: DiskItemAnswer[],
  onProgress: (done: number) => void,
): Promise<number[]> {
  const refused: number[] = [];
  for (let start = 0; start < answers.length; start += ANSWERS_AT_ONCE) {
    const part = answers.slice(start, start + ANSWERS_AT_ONCE);
    refused.push(...(await api.answerDiskItems(disk.name, part)).refused);
    onProgress(start + part.length);
  }
  return refused;
}

/** Tries a failed item again, with the answer it had. */
export async function retryItem(disk: ImportDisk, itemId: number) {
  await api.importDisk(disk.name, [itemId]);
}

export function useDiskError() {
  const errorMessage = useErrorMessage();
  return (error: unknown, conflict = "disk-conflict") => errorMessage(error, conflict);
}

/** After a change to a disk, or to what was found on it. Settles once the page is up to date. */
export function useDiskChanged(name: string) {
  const client = useQueryClient();
  return () =>
    Promise.all([
      client.invalidateQueries({ queryKey: keys.disks }),
      client.invalidateQueries({ queryKey: keys.diskItems(name) }),
      client.invalidateQueries({ queryKey: keys.dashboard }),
    ]);
}

/** Refreshes a list when the number that stands for it changes, and only then. */
export function useRefreshOn(count: number | string, queryKey: readonly unknown[]) {
  const client = useQueryClient();
  const last = useRef(count);
  // biome-ignore lint/correctness/useExhaustiveDependencies: the key is a new array each time
  useEffect(() => {
    if (last.current === count) return;
    last.current = count;
    void client.invalidateQueries({ queryKey });
  }, [count]);
}

/** What was found on a disk with one status, a page at a time. */
export function useDiskItems(name: string, status: StatusKind, search: string, refreshOn: string) {
  const queryKey = [...keys.diskItems(name), status];
  useRefreshOn(refreshOn, queryKey);
  return useInfiniteQuery({
    queryKey: [...queryKey, search],
    queryFn: ({ pageParam }) => api.diskItems(name, status, search, pageParam),
    initialPageParam: null as number | null,
    getNextPageParam: (page) => page.next_cursor,
    // Typing narrows the list in place instead of blinking.
    placeholderData: (previous) => previous,
  });
}

/** The first folder of a path, to show what lies together. Empty at the top of the disk. */
export function topFolder(path: string): string {
  const end = path.indexOf("/");
  return end === -1 ? "" : path.slice(0, end);
}

export function lastName(path: string): string {
  return path.slice(path.lastIndexOf("/") + 1);
}

/** Letters and digits only: how two spellings of one name are compared. */
function plainName(title: string): string {
  return title
    .normalize("NFKD")
    .toLowerCase()
    .replace(/[^\p{L}\p{N}]/gu, "");
}

/** The name to offer: a known game's spelling of the file's own name, else that name. A merely
 * similar game is never one press away. */
export function suggestedTitle({ guess, matches }: DiskItem): string {
  const own = guess.title;
  const same = matches.find(({ title }) => plainName(title) === plainName(own))?.title;
  return same === undefined || same.toLowerCase() === own.toLowerCase() ? own : same;
}

/** The answer for an item as `title`, or null while its platform or format is not known. */
export function requestFor(
  item: DiskItem,
  platforms: ImportPlatform[],
  title: string,
  chosenPlatform: Platform | null = null,
): ImportRequest | null {
  const { version, format } = item.guess;
  const platform = item.guess.platform ?? chosenPlatform;
  const formats = platforms.find((choice) => choice.platform === platform)?.formats ?? [];
  const chosen =
    format !== null && formats.includes(format)
      ? format
      : formats.length === 1
        ? formats[0]
        : undefined;
  if (platform === null) return null;
  if (item.guess.system_kind !== null) {
    return {
      title: "",
      platform,
      format: "",
      system_kind: item.guess.system_kind,
      is_tool: false,
      version: null,
    };
  }
  if (chosen === undefined || title.trim() === "") return null;
  return {
    title: title.trim(),
    platform,
    format: chosen,
    system_kind: null,
    is_tool: false,
    version,
  };
}

export function groupBy<T, K>(items: readonly T[], keyOf: (item: T) => K): Map<K, T[]> {
  const groups = new Map<K, T[]>();
  for (const item of items) {
    const key = keyOf(item);
    const group = groups.get(key);
    if (group) group.push(item);
    else groups.set(key, [item]);
  }
  return groups;
}
