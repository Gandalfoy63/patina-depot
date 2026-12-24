import type { DiskItem } from "@patina/bindings/DiskItem";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import type { ImportPlatform } from "@patina/bindings/ImportPlatform";
import { useQuery } from "@tanstack/react-query";
import { api } from "../../lib/api";
import { keys } from "../../lib/queries";
import { ImportDialog } from "../ImportDialog";
import { giveAnswer, lastName, suggestedTitle, useDiskChanged } from "./disk";

/** The owner says what an item is. It is imported right after. */
export function AnswerDialog({
  disk,
  item,
  platforms,
  onClose,
}: {
  disk: ImportDisk;
  item: DiskItem;
  platforms: ImportPlatform[];
  onClose: () => void;
}) {
  const changed = useDiskChanged(disk.name);
  // Knows which system files and tools can be imported. Games work without it.
  const inbox = useQuery({ queryKey: keys.imports, queryFn: api.imports });
  return (
    <ImportDialog
      name={lastName(item.path)}
      guess={item.guess}
      matches={item.matches}
      platforms={platforms}
      systemKinds={inbox.data?.system_kinds ?? []}
      hasTools={inbox.data?.has_tools_folder ?? false}
      isAnswer
      initialTitle={suggestedTitle(item)}
      submit={(request) => giveAnswer(disk, item.id, { kind: "import", request })}
      onClose={onClose}
      onDone={() => {
        void changed();
        onClose();
      }}
    />
  );
}
