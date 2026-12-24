import type { ImportGuess } from "@patina/bindings/ImportGuess";
import type { ImportInbox } from "@patina/bindings/ImportInbox";
import type { ImportRequest } from "@patina/bindings/ImportRequest";
import type { Platform } from "@patina/bindings/Platform";
import type { RecognisedGame } from "@patina/bindings/RecognisedGame";
import type { SystemFileKind } from "@patina/bindings/SystemFileKind";
import { Button, Dialog, Field, Input, Select } from "@patina/ui";
import { useMutation } from "@tanstack/react-query";
import { FolderInput } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../i18n/I18n";
import { useErrorMessage } from "../lib/queries";

/** The "What is it" value for an ordinary game. */
const GAME = "game";
const TOOL = "tool";

type ImportDialogProps = {
  /** File or folder name, as the owner knows it. */
  name: string;
  guess: ImportGuess;
  matches: RecognisedGame[];
  platforms: ImportInbox["platforms"];
  systemKinds: ImportInbox["system_kinds"];
  hasTools: boolean;
  /** Answers a question about a disk: the item is then imported by itself. */
  isAnswer?: boolean;
  /** Fills the title in place of the first match. */
  initialTitle?: string;
  submit: (request: ImportRequest) => Promise<void>;
  onClose: () => void;
  onDone: () => void;
};

/** What an item is: a game with its platform and format, system files or a tool. */
export function ImportDialog({
  name,
  guess,
  matches,
  platforms,
  systemKinds,
  hasTools,
  isAnswer = false,
  initialTitle,
  submit,
  onClose,
  onDone,
}: ImportDialogProps) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const [what, setWhat] = useState<SystemFileKind | typeof GAME | typeof TOOL>(
    guess.system_kind ?? GAME,
  );
  const isTool = what === TOOL;
  const systemKind = systemKinds.find((choice) => choice.kind === what);
  const [title, setTitle] = useState(initialTitle ?? matches[0]?.title ?? guess.title);
  const [version, setVersion] = useState(guess.version ?? "");
  const [platform, setPlatform] = useState<Platform | "">(guess.platform ?? "");
  const formats = platforms.find((choice) => choice.platform === platform)?.formats ?? [];
  const guessedFormat = guess.format ?? "";
  const [format, setFormat] = useState(formats.includes(guessedFormat) ? guessedFormat : "");
  const chosenFormat = formats.length === 1 ? (formats[0] ?? "") : format;

  const start = useMutation({
    mutationFn: () =>
      submit(
        systemKind || isTool
          ? {
              title: "",
              platform: systemKind?.platform ?? "pc",
              format: "",
              system_kind: systemKind?.kind ?? null,
              is_tool: isTool,
              version: null,
            }
          : {
              title: title.trim(),
              platform: platform as Platform,
              format: chosenFormat,
              system_kind: null,
              is_tool: false,
              version: version.trim() || null,
            },
      ),
    onSuccess: onDone,
  });
  const canImport =
    isTool ||
    systemKind !== undefined ||
    (title.trim() !== "" && platform !== "" && chosenFormat !== "");
  const whatOptions = [
    { value: GAME, label: t("imports-what-game") },
    ...(hasTools ? [{ value: TOOL, label: t("imports-what-tool") }] : []),
    ...systemKinds.map((choice) => ({
      value: choice.kind,
      label: t(`system-kind-${choice.kind}`),
    })),
  ];

  const platformOptions = [
    { value: "", label: t("imports-choose-platform") },
    ...platforms.map((choice) => ({
      value: choice.platform,
      label: t(`platform-${choice.platform}`),
    })),
  ];
  const formatOptions = [
    { value: "", label: t("imports-choose-format") },
    ...formats.map((value) => ({
      value,
      label: value === "folder" ? t("format-folder") : `.${value}`,
    })),
  ];

  return (
    <Dialog
      isOpen
      title={t(
        isAnswer
          ? "disk-answer-title"
          : isTool
            ? "imports-dialog-title-tool"
            : systemKind
              ? "imports-dialog-title-system"
              : "imports-dialog-title",
      )}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            icon={FolderInput}
            disabled={!canImport}
            isLoading={start.isPending}
            onClick={() => start.mutate()}
          >
            {t("action-import")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-fg-muted">
          {t(
            isAnswer
              ? "disk-answer-help"
              : systemKind || isTool
                ? "imports-dialog-help-system"
                : "imports-dialog-help",
            { name },
          )}
        </p>
        <Field label={t("field-import-what")}>
          {(id) => (
            <Select
              id={id}
              data-autofocus={systemKind !== undefined || undefined}
              options={whatOptions}
              value={what}
              onChange={(value) => setWhat(value as SystemFileKind | typeof GAME | typeof TOOL)}
            />
          )}
        </Field>
        {systemKind || isTool ? (
          <p className="reveal-in text-fg-muted">
            {t(
              isTool
                ? "imports-tool-help"
                : isAnswer
                  ? "disk-answer-system-help"
                  : "imports-system-help",
            )}
          </p>
        ) : (
          <>
            <Field label={t("field-title")}>
              {(id) => (
                <Input
                  id={id}
                  data-autofocus
                  value={title}
                  onChange={(event) => setTitle(event.target.value)}
                />
              )}
            </Field>
            {matches.length > 0 ? (
              <fieldset className="flex flex-wrap items-center gap-2">
                <legend className="mb-2 text-fg-muted text-sm">{t("imports-matches")}</legend>
                {matches.map((match) => (
                  <Button
                    key={match.title}
                    size="sm"
                    variant={match.title === title ? "accent" : "secondary"}
                    aria-pressed={match.title === title}
                    onClick={() => setTitle(match.title)}
                  >
                    {match.title}
                  </Button>
                ))}
              </fieldset>
            ) : (
              !guess.is_verified && (
                <p className="text-fg-muted text-sm">{t("imports-not-recognised")}</p>
              )
            )}
            <Field label={t("field-platform")}>
              {(id) => (
                <Select
                  id={id}
                  options={platformOptions}
                  value={platform}
                  onChange={(value) => {
                    setPlatform(value as Platform | "");
                    setFormat("");
                  }}
                />
              )}
            </Field>
            {formats.length > 1 && (
              <Field
                className="reveal-in"
                label={t("field-format")}
                description={t("field-format-help")}
              >
                {(id) => (
                  <Select id={id} options={formatOptions} value={format} onChange={setFormat} />
                )}
              </Field>
            )}
            <Field label={t("field-version")} description={t("imports-version-help")}>
              {(id) => (
                <Input
                  id={id}
                  value={version}
                  maxLength={64}
                  onChange={(event) => setVersion(event.target.value)}
                />
              )}
            </Field>
          </>
        )}
        {start.error && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(start.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}
