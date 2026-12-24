import type { DiskAnswer } from "@patina/bindings/DiskAnswer";
import type { DiskItem } from "@patina/bindings/DiskItem";
import type { DiskItemAnswer } from "@patina/bindings/DiskItemAnswer";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import type { ImportPlatform } from "@patina/bindings/ImportPlatform";
import type { Platform } from "@patina/bindings/Platform";
import { Button, Checkbox, MotionList, Progress, Select } from "@patina/ui";
import { useMutation } from "@tanstack/react-query";
import { Check, FolderInput, Pencil } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { type Outcome, useAnswering } from "./answering";
import {
  giveAnswer,
  giveAnswers,
  groupBy,
  lastName,
  requestFor,
  suggestedTitle,
  topFolder,
  useDiskChanged,
  useDiskError,
} from "./disk";
import { ItemList, type Whole } from "./ItemList";
import { ItemName } from "./ItemName";

type Props = { disk: ImportDisk; platforms: ImportPlatform[] };

/** What a disk holds that is not known for certain. Nothing else waits for these answers. */
export function Questions({ disk, platforms }: Props) {
  return (
    <ItemList disk={disk} status="needs_answer" count={disk.counts.to_answer}>
      {(items, whole) => (
        <QuestionGroups disk={disk} platforms={platforms} items={items} whole={whole} />
      )}
    </ItemList>
  );
}

function QuestionGroups({
  disk,
  platforms,
  items,
  whole,
}: Props & { items: DiskItem[]; whole: Whole }) {
  const { t } = useI18n();
  const [selected, setSelected] = useState<ReadonlySet<number>>(new Set());
  const { ask, report } = useAnswering();
  const groups = groupBy(items, (item) => topFolder(item.path));
  // An answered item leaves the list, and the selection with it.
  const chosen = items.filter((item) => selected.has(item.id));

  const toggle = (ids: number[], isSelected: boolean) =>
    setSelected((current) => {
      const next = new Set(current);
      for (const id of ids) {
        if (isSelected) next.add(id);
        else next.delete(id);
      }
      return next;
    });

  // A folder is chosen whole, with what is on the pages not loaded yet.
  const selectFolder = useMutation({
    mutationFn: async (folder: string) => {
      const all = await whole.loadAll();
      if (all)
        toggle(
          all.filter((item) => topFolder(item.path) === folder).map((item) => item.id),
          true,
        );
    },
  });

  return (
    <div className="flex flex-col gap-4">
      {chosen.length > 0 && (
        <Bulk
          disk={disk}
          platforms={platforms}
          items={chosen}
          onClear={() => setSelected(new Set())}
          onAnswered={(next) => {
            report(next);
            // What was refused stays chosen no longer than the rest.
            setSelected(new Set());
          }}
        />
      )}
      {[...groups].map(([folder, group]) => {
        const ids = group.map((item) => item.id);
        const all = whole.folders.find((known) => known.folder === folder)?.count ?? ids.length;
        const isPartial = all > ids.length;
        return (
          <section key={folder} className="flex flex-col gap-2" aria-label={folder || disk.name}>
            <Checkbox
              label={
                <span className="break-all font-semibold">
                  {t("disk-question-folder", { folder: folder || disk.name, count: all })}
                </span>
              }
              disabled={selectFolder.isPending}
              checked={!isPartial && ids.every((id) => selected.has(id))}
              onChange={(isSelected) =>
                isSelected && isPartial ? selectFolder.mutate(folder) : toggle(ids, isSelected)
              }
            />
            {isPartial && (
              <p role="status" className="text-fg-muted tabular-nums">
                {selectFolder.isPending
                  ? t("disk-question-loading", { count: ids.length, total: all })
                  : t("disk-question-shown", { count: ids.length, total: all })}
              </p>
            )}
            <MotionList
              as="ul"
              items={group}
              itemKey={(item) => item.id}
              className="flex flex-col divide-y divide-border rounded-md border border-border"
            >
              {(item) => (
                <Question
                  disk={disk}
                  item={item}
                  platforms={platforms}
                  isSelected={selected.has(item.id)}
                  onSelect={(isSelected) => toggle([item.id], isSelected)}
                  onChoose={() => ask(disk, item)}
                />
              )}
            </MotionList>
          </section>
        );
      })}
    </div>
  );
}

function Question({
  disk,
  item,
  platforms,
  isSelected,
  onSelect,
  onChoose,
}: {
  disk: ImportDisk;
  item: DiskItem;
  platforms: ImportPlatform[];
  isSelected: boolean;
  onSelect: (isSelected: boolean) => void;
  onChoose: () => void;
}) {
  const { t } = useI18n();
  const errorMessage = useDiskError();
  const changed = useDiskChanged(disk.name);
  const answer = useMutation({
    mutationFn: (given: DiskAnswer) => giveAnswer(disk, item.id, given),
    // Busy until the list is up to date and the row leaves.
    onSuccess: changed,
  });
  const title = suggestedTitle(item);
  const request = requestFor(item, platforms, title);
  const isLeaving = answer.variables?.kind === "leave_alone";
  return (
    <li className="flex flex-col gap-2 p-3">
      <div className="flex flex-wrap items-center gap-3">
        <Checkbox
          label={<span className="sr-only">{t("disk-question-select", { name: item.path })}</span>}
          checked={isSelected}
          onChange={onSelect}
        />
        <ItemName item={item} />
        <div className="flex flex-wrap items-center gap-2">
          {request && (
            <Button
              size="sm"
              variant="accent"
              icon={Check}
              className="h-auto min-h-8 max-w-full whitespace-normal py-1 text-left"
              isLoading={answer.isPending && !isLeaving}
              onClick={() => answer.mutate({ kind: "import", request })}
            >
              {item.guess.system_kind === null
                ? t("action-it-is", { title })
                : t("action-import-as", { kind: t(`system-kind-${item.guess.system_kind}`) })}
            </Button>
          )}
          <Button
            size="sm"
            icon={Pencil}
            variant={request ? "secondary" : "accent"}
            disabled={answer.isPending}
            onClick={onChoose}
          >
            {t(request ? "action-something-else" : "action-say-what")}
          </Button>
          <Button
            size="sm"
            variant="ghost"
            isLoading={answer.isPending && isLeaving}
            onClick={() => answer.mutate({ kind: "leave_alone" })}
          >
            {t("action-leave-alone")}
          </Button>
        </div>
      </div>
      {answer.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(answer.error)}
        </p>
      )}
    </li>
  );
}

/** One answer for several items at once. */
function Bulk({
  disk,
  platforms,
  items,
  onClear,
  onAnswered,
}: Props & {
  items: DiskItem[];
  onClear: () => void;
  onAnswered: (outcome: Outcome) => void;
}) {
  const { t } = useI18n();
  const errorMessage = useDiskError();
  const changed = useDiskChanged(disk.name);
  const [platform, setPlatform] = useState<Platform | "">("");
  const [done, setDone] = useState(0);
  const needsPlatform = items.some((item) => item.guess.platform === null);
  const answers = items.flatMap((item) => {
    const request = requestFor(item, platforms, suggestedTitle(item), platform || null);
    const answer: DiskAnswer | null = request && { kind: "import", request };
    return answer ? [{ id: item.id, answer }] : [];
  });
  const run = useMutation({
    mutationFn: async (list: DiskItemAnswer[]) => {
      setDone(0);
      const names = new Map(items.map((item) => [item.id, lastName(item.path)]));
      const refused = await giveAnswers(disk, list, setDone);
      onAnswered({
        answered: list.length - refused.length,
        refused: refused.map((id) => names.get(id) ?? String(id)),
      });
    },
    // Also after an error: the ones before it are answered.
    onSettled: changed,
  });
  const isLeaving = run.variables?.[0]?.answer.kind === "leave_alone";
  return (
    <div className="reveal-in sticky top-2 z-10 flex flex-col gap-3 rounded-md border border-border-strong bg-surface-raised p-3 shadow-overlay">
      <div className="flex flex-wrap items-center gap-3">
        <p role="status" className="font-semibold tabular-nums">
          {t("disk-selected", { count: items.length })}
        </p>
        {needsPlatform && (
          <Select
            aria-label={t("field-platform")}
            value={platform}
            onChange={(value) => setPlatform(value as Platform | "")}
            options={[
              { value: "", label: t("imports-choose-platform") },
              ...platforms.map((choice) => ({
                value: choice.platform,
                label: t(`platform-${choice.platform}`),
              })),
            ]}
          />
        )}
        <Button
          size="sm"
          variant="accent"
          icon={FolderInput}
          disabled={answers.length === 0}
          isLoading={run.isPending && !isLeaving}
          onClick={() => run.mutate(answers)}
        >
          {t("action-use-suggested", { count: answers.length })}
        </Button>
        <Button
          size="sm"
          isLoading={run.isPending && isLeaving}
          onClick={() =>
            run.mutate(items.map(({ id }) => ({ id, answer: { kind: "leave_alone" } })))
          }
        >
          {t("action-leave-alone")}
        </Button>
        <Button size="sm" variant="ghost" onClick={onClear}>
          {t("action-clear-selection")}
        </Button>
      </div>
      {answers.length < items.length && (
        <p className="text-fg-muted">
          {t("disk-selected-unknown", { count: items.length - answers.length })}
        </p>
      )}
      {run.isPending && (
        <Progress
          label={t("disk-bulk-progress")}
          value={run.variables.length > 0 ? done / run.variables.length : undefined}
        />
      )}
      {run.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(run.error)}
        </p>
      )}
    </div>
  );
}
