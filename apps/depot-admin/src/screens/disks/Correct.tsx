import type { DiskAnswer } from "@patina/bindings/DiskAnswer";
import type { DiskItem } from "@patina/bindings/DiskItem";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { Button } from "@patina/ui";
import { useMutation } from "@tanstack/react-query";
import { useI18n } from "../../i18n/I18n";
import { useAnswering } from "./answering";
import { giveAnswer, useDiskChanged, useDiskError } from "./disk";

/** The ways out of a wrong answer, or of a wrong guess of the Depot. */
export function Correct({ disk, item }: { disk: ImportDisk; item: DiskItem }) {
  const { t } = useI18n();
  const { ask } = useAnswering();
  const errorMessage = useDiskError();
  const changed = useDiskChanged(disk.name);
  const answer = useMutation({
    mutationFn: (given: DiskAnswer) => giveAnswer(disk, item.id, given),
    onSuccess: changed,
  });
  const pending = answer.isPending ? answer.variables.kind : null;
  return (
    <>
      <Button size="sm" disabled={answer.isPending} onClick={() => ask(disk, item)}>
        {t("action-something-else")}
      </Button>
      {item.is_answered && (
        <Button
          size="sm"
          variant="ghost"
          disabled={answer.isPending}
          isLoading={pending === "reset"}
          onClick={() => answer.mutate({ kind: "reset" })}
        >
          {t("action-ask-again")}
        </Button>
      )}
      <Button
        size="sm"
        variant="ghost"
        disabled={answer.isPending}
        isLoading={pending === "leave_alone"}
        onClick={() => answer.mutate({ kind: "leave_alone" })}
      >
        {t("action-leave-alone")}
      </Button>
      {answer.isError && (
        <p role="alert" className="reveal-in basis-full text-danger">
          {errorMessage(answer.error)}
        </p>
      )}
    </>
  );
}
