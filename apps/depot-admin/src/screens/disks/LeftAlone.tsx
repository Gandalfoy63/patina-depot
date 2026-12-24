import type { DiskItem } from "@patina/bindings/DiskItem";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import type { ImportPlatform } from "@patina/bindings/ImportPlatform";
import type { LeftAloneReason } from "@patina/bindings/LeftAloneReason";
import { Button } from "@patina/ui";
import { useMutation } from "@tanstack/react-query";
import { useI18n } from "../../i18n/I18n";
import { api } from "../../lib/api";
import { useAnswering } from "./answering";
import { Correct } from "./Correct";
import {
  giveAnswer,
  groupBy,
  requestFor,
  suggestedTitle,
  useDiskChanged,
  useDiskError,
} from "./disk";
import { ItemList } from "./ItemList";
import { ItemName } from "./ItemName";

/** The owner may know better. Never a console's backup or saves, nor a file still being written. */
const CORRECTABLE: LeftAloneReason[] = ["media", "program"];

type Props = { disk: ImportDisk; platforms: ImportPlatform[] };

/** What stays on the disk, by reason. */
export function LeftAlone({ disk }: { disk: ImportDisk }) {
  const { t } = useI18n();
  const { ask } = useAnswering();
  return (
    <ItemList disk={disk} status="left_alone" count={disk.counts.left_alone}>
      {(items) => {
        const reasons = groupBy(items, ({ status }) =>
          status.kind === "left_alone" ? status.reason : "by_owner",
        );
        return [...reasons].map(([reason, group]) => (
          <section key={reason} className="flex flex-col gap-2">
            <h4 className="font-semibold">{t(`left-alone-${reason}`)}</h4>
            <p className="text-fg-muted">{t(`left-alone-${reason}-help`)}</p>
            <ul className="flex flex-col divide-y divide-border rounded-md border border-border">
              {group.map((item) => (
                <li key={item.id} className="flex flex-wrap items-center gap-3 p-3">
                  <ItemName item={item} />
                  {reason === "by_owner" && <AskAgain diskName={disk.name} item={item} />}
                  {CORRECTABLE.includes(reason) && (
                    <Button size="sm" variant="ghost" onClick={() => ask(disk, item)}>
                      {t("action-it-is-a-game")}
                    </Button>
                  )}
                </li>
              ))}
            </ul>
          </section>
        ));
      }}
    </ItemList>
  );
}

function AskAgain({ diskName, item }: { diskName: string; item: DiskItem }) {
  const { t } = useI18n();
  const errorMessage = useDiskError();
  const changed = useDiskChanged(diskName);
  const reset = useMutation({
    mutationFn: () => api.answerDiskItem(diskName, item.id, { kind: "reset" }),
    onSuccess: changed,
  });
  return (
    <>
      <Button size="sm" variant="ghost" isLoading={reset.isPending} onClick={() => reset.mutate()}>
        {t("action-ask-again")}
      </Button>
      {reset.isError && (
        <p role="alert" className="reveal-in basis-full text-danger">
          {errorMessage(reset.error)}
        </p>
      )}
    </>
  );
}

/** Already in the library, or there several times: the owner picks the copy to keep. */
export function Duplicates({ disk, platforms }: Props) {
  return (
    <ItemList disk={disk} status="duplicate" count={disk.counts.duplicates}>
      {(items) => (
        <ul className="flex flex-col divide-y divide-border rounded-md border border-border">
          {items.map((item) => (
            <Duplicate key={item.id} disk={disk} item={item} platforms={platforms} />
          ))}
        </ul>
      )}
    </ItemList>
  );
}

function Duplicate({ disk, item, platforms }: Props & { item: DiskItem }) {
  const { t } = useI18n();
  const errorMessage = useDiskError();
  const changed = useDiskChanged(disk.name);
  const request = requestFor(item, platforms, suggestedTitle(item));
  const pick = useMutation({
    mutationFn: async () => {
      if (request) await giveAnswer(disk, item.id, { kind: "import", request });
    },
    onSuccess: changed,
  });
  const hasCopies = item.same_as.length > 0;
  return (
    <li className="flex flex-col gap-2 p-3">
      <div className="flex flex-wrap items-center gap-3">
        <ItemName item={item} />
        {hasCopies && request && (
          <Button size="sm" isLoading={pick.isPending} onClick={() => pick.mutate()}>
            {t("action-import-this-copy")}
          </Button>
        )}
        <Correct disk={disk} item={item} />
      </div>
      {hasCopies ? (
        <div className="text-fg-muted">
          <p>{t("disk-same-as")}</p>
          <ul className="break-all font-mono text-xs">
            {item.same_as.map((path) => (
              <li key={path}>{path}</li>
            ))}
          </ul>
        </div>
      ) : (
        <p className="text-fg-muted">{t("disk-already-there")}</p>
      )}
      {pick.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(pick.error)}
        </p>
      )}
    </li>
  );
}
