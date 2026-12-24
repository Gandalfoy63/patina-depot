import type { DiskItem } from "@patina/bindings/DiskItem";
import type { ImportDisk } from "@patina/bindings/ImportDisk";
import { createContext, useContext } from "react";

/** What became of several answers given together. */
export type Outcome = { answered: number; refused: string[] };

type Answering = {
  /** Opens the dialog that says what an item is. */
  ask: (disk: ImportDisk, item: DiskItem) => void;
  report: (outcome: Outcome) => void;
};

/**
 * Held by the page: the lists under it change while a disk is looked through
 * and go once their last item is answered, and must take neither the dialog
 * nor the outcome with them.
 */
export const AnsweringContext = createContext<Answering>({
  ask: () => undefined,
  report: () => undefined,
});

export const useAnswering = () => useContext(AnsweringContext);
