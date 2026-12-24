import type { SettingField } from "@patina/bindings/SettingField";
import { Badge, Button, IconButton, Input, Select, Switch, Textarea } from "@patina/ui";
import { Clock, Eye, EyeOff, Lock, RotateCcw, Server, TriangleAlert, X } from "lucide-react";
import { type ReactNode, useId, useState } from "react";
import { useI18n } from "../../i18n/I18n";
import { changeOf, isSecret, useDrafts } from "./drafts";
import { FolderChoice } from "./FolderChoice";
import { Row } from "./Row";

/** What a value looks like. Addresses and paths, the same in every language. */
const EXAMPLES: Record<string, string> = {
  public_url: "https://192.168.1.20:8787",
  trusted_proxy: "172.18.0.2",
  storage_paths: "/games",
  import_dir: "/import",
  backup_dir: "/backups",
  prowlarr_url: "http://prowlarr:9696",
  flaresolverr_url: "http://flaresolverr:8191",
  qbittorrent_url: "http://qbittorrent:8080",
  downloads_path_map: "/downloads=/import/downloads",
};
const LOG_LEVELS = ["error", "warn", "info", "debug", "trace"];
const LIST_ROWS = 3;

type ControlProps = {
  field: SettingField;
  id: string;
  describedBy: string;
  isInvalid: boolean;
};

/** One setting: its control, where its value comes from and what is wrong with it. */
export function SettingRow({ field, extra }: { field: SettingField; extra?: ReactNode }) {
  const { t } = useI18n();
  const { drafts, problems, setDraft } = useDrafts();
  const id = useId();
  const helpId = `${id}-help`;
  const problemId = `${id}-problem`;
  const problem = problems[field.name];
  const draft = drafts[field.name];
  const isBlank = draft !== undefined && (draft ?? "").trim() === "";
  const canReset = field.source === "settings" && !isSecret(field) && !isBlank;
  const control: ControlProps = {
    field,
    id,
    describedBy: problem ? `${helpId} ${problemId}` : helpId,
    isInvalid: problem !== undefined,
  };

  const resetLabel = t(
    field.has_environment_value ? "action-use-environment" : "action-clear-setting",
  );
  const reset = canReset && (
    <IconButton
      icon={RotateCcw}
      label={resetLabel}
      aria-label={`${resetLabel}: ${field.label}`}
      onClick={() => setDraft(field.name, null)}
    />
  );
  const notes = (
    <>
      <FolderChoice field={field} />
      {problem && (
        <p id={problemId} role="alert" className="reveal-in flex items-start gap-2 text-danger">
          <TriangleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
          {problem}
        </p>
      )}
      {field.is_unreadable && draft === undefined && (
        <p className="flex items-start gap-2 text-warning">
          <TriangleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
          {t("setting-unreadable")}
        </p>
      )}
      <Outcome field={field} />
      {extra}
      <div className="flex flex-wrap items-center gap-2 empty:hidden">
        {field.source === "environment" && !changeOf(field, drafts) && (
          <Badge icon={Server}>{t("setting-from-environment")}</Badge>
        )}
        {field.needs_restart && (
          <Badge tone="info" icon={Clock}>
            {t("setting-waits")}
          </Badge>
        )}
      </div>
    </>
  );

  if (field.kind === "switch") {
    const saved = field.value ?? field.default_value ?? "false";
    return (
      <div
        data-setting={field.name}
        className="flex flex-col items-start gap-2 py-4 first:pt-0 last:pb-0 *:first:w-full"
      >
        <Switch
          label={field.label}
          description={field.help}
          checked={(draft ?? (draft === null ? field.default_value : saved)) === "true"}
          onChange={(checked) => {
            const text = String(checked);
            setDraft(field.name, text === saved ? undefined : text);
          }}
        />
        {notes}
        {reset}
      </div>
    );
  }
  return (
    <Row
      name={field.name}
      id={isSecret(field) && field.is_set && typeof draft !== "string" ? undefined : id}
      label={field.label}
      help={field.help}
      helpId={helpId}
    >
      {isSecret(field) ? (
        <SecretControl {...control} />
      ) : (
        <div className="flex w-full items-start gap-2">
          <PlainControl {...control} />
          {reset}
        </div>
      )}
      {notes}
    </Row>
  );
}

/** What an emptied field will do, which its emptiness alone does not say. */
function Outcome({ field }: { field: SettingField }) {
  const { t } = useI18n();
  const { drafts } = useDrafts();
  const draft = drafts[field.name];
  if (draft === undefined || (draft ?? "").trim() !== "") return null;
  const variable = field.environment_variable;
  if (changeOf(field, drafts)) {
    const id = field.has_environment_value
      ? "setting-clears-to-environment"
      : field.default_value
        ? "setting-clears-to-default"
        : "setting-clears";
    return (
      <p className="reveal-in text-fg-muted">
        {t(id, { variable, value: field.default_value ?? "" })}
      </p>
    );
  }
  if (field.source === "environment" && !isSecret(field)) {
    return (
      <p className="reveal-in text-fg-muted">{t("setting-environment-stays", { variable })}</p>
    );
  }
  return null;
}

function PlainControl({ field, id, describedBy, isInvalid }: ControlProps) {
  const { t } = useI18n();
  const { drafts, setDraft } = useDrafts();
  const draft = drafts[field.name];
  const saved = field.value ?? "";
  const value = draft === undefined ? saved : (draft ?? "");
  const change = (text: string) => setDraft(field.name, text === saved ? undefined : text);
  // Emptied, it goes back to the environment's value, not to the default.
  const isBackToEnvironment = draft === null && field.has_environment_value;
  const placeholder = isBackToEnvironment
    ? undefined
    : (field.default_value ?? EXAMPLES[field.name]);
  const shared = { id, value, placeholder, "aria-describedby": describedBy };

  switch (field.kind) {
    case "log_level": {
      const level = value || field.default_value || "";
      const options = LOG_LEVELS.map((name) => ({ value: name, label: t(`log-level-${name}`) }));
      // The environment can hold a finer filter, such as patina_depot=debug.
      if (!LOG_LEVELS.includes(level)) options.push({ value: level, label: level });
      return <Select id={id} value={level} options={options} onChange={change} />;
    }
    case "folder_list":
      return (
        <Textarea
          {...shared}
          rows={LIST_ROWS}
          spellCheck={false}
          aria-invalid={isInvalid}
          className="font-mono"
          onChange={(event) => change(event.target.value)}
        />
      );
    case "number":
      return (
        <Input
          {...shared}
          inputMode="numeric"
          autoComplete="off"
          aria-invalid={isInvalid}
          className="max-w-32 tabular-nums"
          onChange={(event) => change(event.target.value)}
        />
      );
    default:
      return (
        <Input
          {...shared}
          autoComplete="off"
          autoCapitalize="none"
          spellCheck={false}
          aria-invalid={isInvalid}
          onChange={(event) => change(event.target.value)}
        />
      );
  }
}

/** Write only: a saved secret can be replaced or removed, never read. */
function SecretControl({ field, id, describedBy, isInvalid }: ControlProps) {
  const { t } = useI18n();
  const { drafts, setDraft } = useDrafts();
  const [isShown, setIsShown] = useState(false);
  const draft = drafts[field.name];
  // Also one the Depot can no longer open: the owner may not need it any more.
  const remove = (field.source === "settings" || field.is_unreadable) && (
    <Button
      size="sm"
      variant="ghost"
      aria-label={t("action-remove-named", { name: field.label })}
      onClick={() => setDraft(field.name, null)}
    >
      {t("action-remove")}
    </Button>
  );

  if (draft === null) {
    return (
      <Button size="sm" icon={RotateCcw} onClick={() => setDraft(field.name, undefined)}>
        {t("action-keep-secret")}
      </Button>
    );
  }
  if (field.is_set && draft === undefined) {
    return (
      <div className="flex min-h-10 flex-wrap items-center gap-3">
        <span className="flex items-center gap-2 text-fg-muted">
          <Lock size={16} aria-hidden />
          {t("secret-set")}
        </span>
        <Button
          size="sm"
          aria-label={t("action-replace-named", { name: field.label })}
          onClick={() => setDraft(field.name, "")}
        >
          {t("action-replace")}
        </Button>
        {remove}
      </div>
    );
  }

  const isList = field.kind === "secret_list";
  const isReplacing = field.is_set;
  // Text masked by the browser, not a password field: the browser would offer
  // to save these keys over the owner's own sign-in.
  const mask = isShown ? undefined : "[-webkit-text-security:disc]";
  const shared = {
    id,
    value: draft ?? "",
    autoFocus: isReplacing,
    autoComplete: "off",
    autoCapitalize: "none",
    spellCheck: false,
    "aria-describedby": describedBy,
    "aria-invalid": isInvalid,
    "data-1p-ignore": true,
  };
  const change = (text: string) =>
    setDraft(field.name, text === "" && !isReplacing ? undefined : text);
  return (
    <div className="flex w-full items-start gap-2">
      {isList ? (
        <Textarea
          {...shared}
          rows={LIST_ROWS}
          className={mask}
          onChange={(event) => change(event.target.value)}
        />
      ) : (
        <Input {...shared} className={mask} onChange={(event) => change(event.target.value)} />
      )}
      <IconButton
        icon={isShown ? EyeOff : Eye}
        label={t(isShown ? "action-hide-secret" : "action-show-secret")}
        aria-pressed={isShown}
        onClick={() => setIsShown(!isShown)}
      />
      {isReplacing && (
        <IconButton
          icon={X}
          label={t("action-keep-secret")}
          onClick={() => setDraft(field.name, undefined)}
        />
      )}
      {!isReplacing && draft === undefined && remove}
    </div>
  );
}
