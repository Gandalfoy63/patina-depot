import type { DiskItem } from "@patina/bindings/DiskItem";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { Button, MotionList } from "@patina/ui";
import { useMutation } from "@tanstack/react-query";
import { CircleAlert, RotateCcw } from "lucide-react";
import { useI18n } from "../../i18n/I18n";
import { Correct } from "./Correct";
import { retryItem, useDiskChanged, useDiskError } from "./disk";
import { ItemList } from "./ItemList";
import { ItemName } from "./ItemName";

/** What could not be imported, why, and another try. The files are where they were. */
export function Failures({ disk }: { disk: ImportDisk }) {
  return (
    <ItemList disk={disk} status="failed" count={disk.counts.failed}>
      {(items) => (
        <MotionList
          as="ul"
          items={items}
          itemKey={(item) => item.id}
          className="flex flex-col divide-y divide-border rounded-md border border-border"
        >
          {(item) => <Failure disk={disk} item={item} />}
        </MotionList>
      )}
    </ItemList>
  );
}

function Failure({ disk, item }: { disk: ImportDisk; item: DiskItem }) {
  const { t } = useI18n();
  const errorMessage = useDiskError();
  const changed = useDiskChanged(disk.name);
  const retry = useMutation({
    mutationFn: () => retryItem(disk, item.id),
    onSuccess: changed,
  });
  const code = item.status.kind === "failed" ? item.status.code : "other";
  return (
    <li className="flex flex-col gap-2 p-3">
      <div className="flex flex-wrap items-center gap-3">
        <ItemName item={item} />
        <Button
          size="sm"
          icon={RotateCcw}
          disabled={!disk.is_available}
          isLoading={retry.isPending}
          onClick={() => retry.mutate()}
        >
          {t("action-retry")}
        </Button>
        <Correct disk={disk} item={item} />
      </div>
      <p className="flex items-start gap-2 text-danger">
        <CircleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
        {t(`disk-problem-${code}`)}
      </p>
      {retry.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(retry.error)}
        </p>
      )}
    </li>
  );
}
