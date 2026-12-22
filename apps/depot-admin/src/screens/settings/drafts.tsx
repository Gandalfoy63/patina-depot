import type { SettingChange } from "@patina/bindings/SettingChange";
import type { SettingField } from "@patina/bindings/SettingField";
import type { SettingGroup } from "@patina/bindings/SettingGroup";
import type { SettingProblem } from "@patina/bindings/SettingProblem";
import {
  createContext,
  type ReactNode,
  useCallback,
  useContext,
  useEffect,
  useMemo,
  useState,
} from "react";

/** What was typed: text, or `null` to remove the saved value. Absent: not touched. */
export type Drafts = Readonly<Record<string, string | null>>;
type Problems = Readonly<Record<string, string>>;

/** Saved with the Depot's own settings, apart from the ones the server lists. */
export const DEPOT_NAME = "depot_name";
export const ACCESS_MODE = "access_mode";
export const DEPOT_FIELDS: Partial<Record<SettingGroup, string>> = {
  general: DEPOT_NAME,
  access: ACCESS_MODE,
};

type DraftsValue = {
  drafts: Drafts;
  problems: Problems;
  /** `undefined` forgets what was typed. */
  setDraft: (name: string, value: string | null | undefined) => void;
  forget: (names: readonly string[]) => void;
  /** Forgets what was sent, and keeps what was typed since. */
  forgetSent: (names: readonly string[], sent: Drafts) => void;
  setProblems: (problems: readonly SettingProblem[]) => void;
};

const DraftsContext = createContext<DraftsValue | null>(null);

function without<T>(record: Readonly<Record<string, T>>, names: readonly string[]) {
  return Object.fromEntries(Object.entries(record).filter(([name]) => !names.includes(name)));
}

/**
 * What was typed in Settings and not saved yet. It sits above the pages, so
 * looking something up in another one loses nothing. Memory only: it can hold
 * keys.
 */
export function DraftsProvider({ children }: { children: ReactNode }) {
  const [drafts, setDrafts] = useState<Drafts>({});
  const [problems, setProblemMap] = useState<Problems>({});

  const forget = useCallback((names: readonly string[]) => {
    setDrafts((current) => without(current, names));
    setProblemMap((current) => without(current, names));
  }, []);
  const forgetSent = useCallback((names: readonly string[], sent: Drafts) => {
    setDrafts((current) =>
      without(
        current,
        names.filter((name) => current[name] === sent[name]),
      ),
    );
  }, []);
  const setDraft = useCallback((name: string, value: string | null | undefined) => {
    setDrafts((current) =>
      value === undefined ? without(current, [name]) : { ...current, [name]: value },
    );
    setProblemMap((current) => (name in current ? without(current, [name]) : current));
  }, []);
  const setProblems = useCallback((list: readonly SettingProblem[]) => {
    setProblemMap(Object.fromEntries(list.map((problem) => [problem.name, problem.message])));
  }, []);

  const hasDrafts = Object.keys(drafts).length > 0;
  useEffect(() => {
    if (!hasDrafts) return;
    const warn = (event: BeforeUnloadEvent) => event.preventDefault();
    window.addEventListener("beforeunload", warn);
    return () => window.removeEventListener("beforeunload", warn);
  }, [hasDrafts]);

  const value = useMemo(
    () => ({ drafts, problems, setDraft, forget, forgetSent, setProblems }),
    [drafts, problems, setDraft, forget, forgetSent, setProblems],
  );
  return <DraftsContext value={value}>{children}</DraftsContext>;
}

export function useDrafts(): DraftsValue {
  const value = useContext(DraftsContext);
  if (!value) throw new Error("useDrafts is used outside DraftsProvider.");
  return value;
}

export const isSecret = (field: SettingField) =>
  field.kind === "secret" || field.kind === "secret_list";

/** What saving this draft would send, or `null` when it changes nothing. */
export function changeOf(field: SettingField, drafts: Drafts): SettingChange | null {
  const draft = drafts[field.name];
  if (draft === undefined) return null;
  const text = draft?.trim() ?? "";
  if (text === "") {
    // An empty field on a secret is one that was opened and left alone.
    if (draft !== null && isSecret(field)) return null;
    const isSaved = field.source === "settings" || field.is_unreadable;
    return isSaved ? { name: field.name, value: null } : null;
  }
  return text === field.value ? null : { name: field.name, value: text };
}

export function changesOf(fields: readonly SettingField[], drafts: Drafts): SettingChange[] {
  return fields.flatMap((field) => changeOf(field, drafts) ?? []);
}

/** Whether a section holds something typed and not saved. */
export function isGroupEdited(
  group: SettingGroup,
  settings: readonly SettingField[],
  drafts: Drafts,
): boolean {
  const depotField = DEPOT_FIELDS[group];
  const fields = settings.filter((field) => field.group === group);
  return changesOf(fields, drafts).length > 0 || (depotField !== undefined && depotField in drafts);
}
