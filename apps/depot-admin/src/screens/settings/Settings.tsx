import type { AccessMode } from "@patina/bindings/AccessMode";
import type { DepotSettings } from "@patina/bindings/DepotSettings";
import type { SettingField } from "@patina/bindings/SettingField";
import type { SettingGroup } from "@patina/bindings/SettingGroup";
import type { SettingsView } from "@patina/bindings/SettingsView";
import {
  Badge,
  Button,
  cx,
  ErrorState,
  Input,
  Select,
  SelectionMark,
  Skeleton,
  Switch,
} from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Archive,
  CircleAlert,
  CircleCheck,
  Clock,
  Copy,
  Download,
  House,
  LibraryBig,
  Link as LinkIcon,
  type LucideIcon,
  MessagesSquare,
  RotateCw,
  Shield,
  SlidersHorizontal,
  Tags,
  TriangleAlert,
} from "lucide-react";
import { type FormEvent, type ReactNode, type RefObject, useEffect, useId, useRef } from "react";
import { Link, Navigate, NavLink, useParams } from "react-router";
import { useI18n } from "../../i18n/I18n";
import { ApiError, api } from "../../lib/api";
import { useCopy } from "../../lib/clipboard";
import { keys, useErrorMessage, useSettingsChanged } from "../../lib/queries";
import { Panel } from "../Dashboard";
import { useRestart } from "../Restart";
import { AcquisitionPanel } from "./Acquisition";
import {
  ACCESS_MODE,
  changesOf,
  DEPOT_FIELDS,
  DEPOT_NAME,
  isGroupEdited,
  useDrafts,
} from "./drafts";
import { leftFolder, STORAGE_PATHS, withStorageFolder } from "./FolderChoice";
import { Row, Rows } from "./Row";
import { HowTo, ServiceBody, ServiceList, ServiceState } from "./ServiceSettings";
import { SettingRow } from "./SettingRow";
import { ProxyHelp, TRUSTED_PROXY } from "./TrustedProxy";

const SECTIONS: { id: SettingGroup; icon: LucideIcon }[] = [
  { id: "general", icon: House },
  { id: "access", icon: Shield },
  { id: "library", icon: LibraryBig },
  { id: "imports", icon: Download },
  { id: "metadata", icon: Tags },
  { id: "discord", icon: MessagesSquare },
  { id: "backups", icon: Archive },
  { id: "advanced", icon: SlidersHorizontal },
];
const ACCESS_MODES: AccessMode[] = ["lan", "tailscale", "public"];

const LOOPBACK = /^(localhost|127\..*|\[::1\])$/;

export function Settings() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const { section } = useParams();
  const view = useQuery({ queryKey: keys.settingValues, queryFn: api.settingValues });
  const depot = useQuery({ queryKey: keys.settings, queryFn: api.settings });
  const { drafts } = useDrafts();
  const current = SECTIONS.find(({ id }) => id === section);
  if (!current) return <Navigate to="/settings/general" replace />;
  const failure = view.error ?? depot.error;

  const isEdited = (group: SettingGroup) =>
    view.data !== undefined && isGroupEdited(group, view.data.settings, drafts);

  return (
    <>
      <h1 className="text-2xl font-semibold">{t("nav-settings")}</h1>
      <div className="grid items-start gap-8 lg:grid-cols-[14rem_minmax(0,1fr)]">
        <nav
          aria-label={t("settings-sections")}
          data-selection-track
          className="relative isolate flex flex-col gap-1 lg:sticky lg:top-8"
        >
          {SECTIONS.map(({ id, icon: Icon }) => (
            <NavLink
              key={id}
              to={`/settings/${id}`}
              className={({ isActive }) =>
                cx(
                  "relative flex min-h-10 items-center gap-3 rounded-md px-3 py-2 font-semibold outline-none transition-colors duration-(--duration-fast) ease-standard focus-visible:ring-2 focus-visible:ring-accent",
                  isActive ? "text-fg" : "text-fg-muted hover:bg-surface",
                )
              }
            >
              {({ isActive }) => (
                <>
                  {isActive && <SelectionMark className="inset-0 -z-10 rounded-md bg-surface" />}
                  <Icon size={18} className="shrink-0" aria-hidden />
                  <span className="flex-1">{t(`settings-section-${id}`)}</span>
                  {isEdited(id) && (
                    <span
                      role="img"
                      aria-label={t("setting-not-saved")}
                      title={t("setting-not-saved")}
                      className="land-in absolute top-1/2 right-2 -mt-1 size-2 rounded-sm bg-accent"
                    />
                  )}
                </>
              )}
            </NavLink>
          ))}
        </nav>
        <div className="min-w-0">
          {failure ? (
            <ErrorState
              title={t("settings-error")}
              message={errorMessage(failure)}
              action={
                <Button
                  onClick={() => {
                    void view.refetch();
                    void depot.refetch();
                  }}
                >
                  {t("action-retry")}
                </Button>
              }
            />
          ) : view.data && depot.data ? (
            <Section key={current.id} id={current.id} view={view.data} depot={depot.data} />
          ) : (
            <div className="flex flex-col gap-6" aria-busy>
              <Skeleton className="h-12" />
              <Skeleton className="h-64" />
              <Skeleton className="h-16" />
            </div>
          )}
        </div>
      </div>
    </>
  );
}

type SectionProps = { id: SettingGroup; view: SettingsView; depot: DepotSettings };

function Section({ id, view, depot }: SectionProps) {
  const { t } = useI18n();
  const formRef = useRef<HTMLFormElement>(null);
  const save = useSave({ id, view, depot }, formRef);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (save.canSave) save.mutate();
  };
  return (
    <form
      ref={formRef}
      onSubmit={submit}
      aria-labelledby="settings-section"
      className="fade-in flex flex-col gap-6"
    >
      <header className="flex flex-col gap-1">
        <h2 id="settings-section" className="text-xl font-semibold">
          {t(`settings-section-${id}`)}
        </h2>
        <p className="text-fg-muted">{t(`settings-section-${id}-help`)}</p>
      </header>
      <SectionFields id={id} view={view} depot={depot} />
      <SaveBar save={save} view={view} id={id} />
      <Aside id={id} view={view} />
    </form>
  );
}

/** What belongs with a section and is not part of what it saves. */
function Aside({ id, view }: { id: SettingGroup; view: SettingsView }) {
  const { t } = useI18n();
  if (id === "imports") return <AcquisitionPanel />;
  if (id === "discord") {
    return (
      <Link to="/discord" className="self-start rounded-sm text-accent hover:underline">
        {t("discord-open-page")}
      </Link>
    );
  }
  if (id !== "advanced") return null;
  return (
    <>
      <RestartAnytime />
      <Layout view={view} />
      <ShowChecklist />
    </>
  );
}

function SectionFields({ id, view, depot }: SectionProps) {
  const { t } = useI18n();
  const fields = view.settings.filter((field) => field.group === id);
  const own = fields.filter((field) => field.service === null);
  const services = view.services.filter((info) =>
    fields.some((field) => field.service === info.service),
  );

  switch (id) {
    case "general":
      return (
        <Card>
          <DepotNameRow depot={depot} />
          {own.map((field) => (
            <SettingRow
              key={field.name}
              field={field}
              extra={field.name === "public_url" && <UseThisAddress field={field} />}
            />
          ))}
        </Card>
      );
    case "access":
      return (
        <Card>
          <AccessModeRow depot={depot} />
          {own.map((field) => (
            <SettingRow
              key={field.name}
              field={field}
              extra={field.name === TRUSTED_PROXY && <ProxyHelp field={field} />}
            />
          ))}
        </Card>
      );
    case "imports":
      return (
        <>
          <Card>
            <SettingRows fields={own} />
          </Card>
          <Group title={t("settings-search-and-download")} help={t("settings-search-help")}>
            <ServiceList view={view} services={services} />
          </Group>
        </>
      );
    case "metadata":
      return <ServiceList view={view} services={services} />;
    case "discord":
      return (
        <>
          <Panel title={t("discord-sign-in")}>
            <p className="-mt-3 text-fg-muted">{t("discord-sign-in-help")}</p>
            <DiscordSignInHelp view={view} />
            <Rows>
              <SettingRows fields={own} />
            </Rows>
          </Panel>
          {services.map((info) => {
            const botFields = fields.filter((field) => field.service === info.service);
            return (
              <section
                key={info.service}
                className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6"
              >
                <div className="flex items-start justify-between gap-4">
                  <div className="flex flex-col gap-1">
                    <h3 className="text-lg font-semibold">{t("discord-bot")}</h3>
                    <p className="text-fg-muted">{info.purpose}</p>
                  </div>
                  <ServiceState info={info} fields={botFields} />
                </div>
                <ServiceBody info={info} fields={botFields} />
              </section>
            );
          })}
        </>
      );
    default:
      return (
        <Card>
          <SettingRows fields={own} />
        </Card>
      );
  }
}

function SettingRows({ fields }: { fields: SettingField[] }) {
  return fields.map((field) => <SettingRow key={field.name} field={field} />);
}

function Card({ children }: { children: ReactNode }) {
  return (
    <div className="rounded-lg border border-border bg-surface p-6">
      <Rows>{children}</Rows>
    </div>
  );
}

function Group({ title, help, children }: { title: string; help: string; children: ReactNode }) {
  return (
    <section className="flex flex-col gap-3">
      <div className="flex flex-col gap-1">
        <h3 className="text-lg font-semibold">{title}</h3>
        <p className="text-fg-muted">{help}</p>
      </div>
      {children}
    </section>
  );
}

function DepotNameRow({ depot }: { depot: DepotSettings }) {
  const { t } = useI18n();
  const { drafts, setDraft } = useDrafts();
  const id = useId();
  const name = drafts[DEPOT_NAME] ?? depot.name;
  return (
    <Row
      name={DEPOT_NAME}
      id={id}
      label={t("field-depot-name")}
      help={t("field-depot-name-help")}
      helpId={`${id}-help`}
    >
      <Input
        id={id}
        value={name}
        autoComplete="off"
        aria-describedby={`${id}-help`}
        aria-invalid={!name.trim()}
        onChange={(event) =>
          setDraft(DEPOT_NAME, event.target.value === depot.name ? undefined : event.target.value)
        }
      />
      {!name.trim() && (
        <p className="reveal-in flex items-start gap-2 text-danger">
          <TriangleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
          {t("field-depot-name-needed")}
        </p>
      )}
    </Row>
  );
}

function AccessModeRow({ depot }: { depot: DepotSettings }) {
  const { t } = useI18n();
  const { drafts, problems, setDraft } = useDrafts();
  const id = useId();
  const mode = (drafts[ACCESS_MODE] as AccessMode | undefined) ?? depot.access_mode;
  return (
    <Row
      name={ACCESS_MODE}
      id={id}
      label={t("field-access-mode")}
      help={t(`access-mode-${mode}-help`)}
    >
      <Select
        id={id}
        value={mode}
        onChange={(value) => setDraft(ACCESS_MODE, value === depot.access_mode ? undefined : value)}
        options={ACCESS_MODES.map((value) => ({ value, label: t(`access-mode-${value}`) }))}
      />
      {problems[ACCESS_MODE] && (
        <p role="alert" className="reveal-in flex items-start gap-2 text-danger">
          <TriangleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
          {problems[ACCESS_MODE]}
        </p>
      )}
      {depot.access_mode !== depot.running_access_mode && (
        <Badge tone="info" icon={Clock}>
          {t("setting-waits")}
        </Badge>
      )}
    </Row>
  );
}

/** The address of this very page is usually the right one: other devices use it too. */
function UseThisAddress({ field }: { field: SettingField }) {
  const { t } = useI18n();
  const { drafts, setDraft } = useDrafts();
  const { origin, protocol, hostname } = window.location;
  const isUsable = protocol === "https:" && !LOOPBACK.test(hostname);
  const value = drafts[field.name] ?? field.value ?? "";
  if (!isUsable || value !== "") return null;
  return (
    <Button size="sm" icon={LinkIcon} onClick={() => setDraft(field.name, origin)}>
      {t("action-use-address", { address: origin })}
    </Button>
  );
}

function DiscordSignInHelp({ view }: { view: SettingsView }) {
  const { t } = useI18n();
  const { copy, state } = useCopy();
  const portal = view.services.find((info) => info.service === "discord")?.url;
  const redirect = view.discord_redirect_url;
  const isDone =
    redirect !== null &&
    view.settings
      .filter((field) => field.group === "discord" && field.service === null)
      .every((field) => field.is_set);
  return (
    <HowTo
      title={t("service-how-to-set-up")}
      isDone={isDone}
      link={portal ? { url: portal, label: t("discord-open-portal") } : undefined}
    >
      <li>{t("discord-sign-in-step-1")}</li>
      <li>
        {t(redirect ? "discord-sign-in-step-2" : "discord-sign-in-step-2-no-address")}
        {redirect ? (
          <span className="mt-2 flex items-center gap-2">
            <code className="min-w-0 select-all break-all rounded-sm bg-surface px-2 py-1 font-mono text-fg text-xs">
              {redirect}
            </code>
            <Button
              size="sm"
              variant="ghost"
              icon={state === "copied" ? CircleCheck : Copy}
              onClick={() => void copy(redirect)}
            >
              {t(state === "copied" ? "action-copied" : "action-copy-address")}
            </Button>
          </span>
        ) : (
          <>
            {" "}
            <Link to="/settings/general" className="rounded-sm text-accent hover:underline">
              {t("discord-set-address")}
            </Link>
          </>
        )}
      </li>
      <li>{t("discord-sign-in-step-3")}</li>
      {redirect && <li>{t("discord-sign-in-step-4")}</li>}
    </HowTo>
  );
}

/** What the container or the start command decides: read only. */
function Layout({ view }: { view: SettingsView }) {
  const { t } = useI18n();
  return (
    <Group title={t("settings-layout")} help={t("settings-layout-help")}>
      <dl className="divide-y divide-border rounded-lg border border-border bg-surface px-6 py-2">
        {view.layout.map((field) => (
          <div
            key={field.name}
            className="grid gap-x-8 gap-y-2 py-3 lg:grid-cols-[minmax(0,5fr)_minmax(0,6fr)]"
          >
            <dt className="flex flex-col gap-1">
              <span className="font-semibold">{field.label}</span>
              <span className="text-fg-muted">{field.reason}</span>
            </dt>
            <dd className="flex min-w-0 flex-col gap-1">
              <span
                className={cx("break-all", field.value ? "font-mono text-xs" : "text-fg-muted")}
              >
                {field.value ?? t("setting-not-set")}
              </span>
              <span className="break-all font-mono text-fg-subtle text-xs">
                {field.environment_variable}
              </span>
            </dd>
          </div>
        ))}
      </dl>
    </Group>
  );
}

/** Also useful with nothing changed, such as after mounting a missing folder. */
function RestartAnytime() {
  const { t } = useI18n();
  const restart = useRestart();
  return (
    <section className="flex flex-wrap items-center justify-between gap-4 rounded-lg border border-border bg-surface p-6">
      <div className="flex min-w-0 flex-1 basis-64 flex-col gap-1">
        <h3 className="font-semibold">{t("restart-title")}</h3>
        <p className="text-fg-muted">{t("restart-anytime-help")}</p>
      </div>
      <Button icon={RotateCw} onClick={restart.open}>
        {t("action-restart")}
      </Button>
    </section>
  );
}

/** Brings the dashboard's checklist back once it was hidden. */
function ShowChecklist() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const setup = useQuery({ queryKey: keys.setup, queryFn: api.setup });
  const change = useMutation({
    mutationFn: api.hideSetup,
    onSuccess: (saved) => client.setQueryData(keys.setup, saved),
  });
  if (!setup.data || setup.data.is_done) return null;
  return (
    <div className="flex flex-col gap-2 rounded-lg border border-border bg-surface p-6">
      <Switch
        label={t("setup-show")}
        description={t("setup-show-help")}
        checked={!setup.data.is_hidden}
        disabled={change.isPending}
        onChange={(isShown) => change.mutate(!isShown)}
      />
      {change.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(change.error)}
        </p>
      )}
    </div>
  );
}

/** The folder, when the library still has games in it. */
async function gamesLeftIn(folder: string | null): Promise<string | null> {
  if (folder === null) return null;
  const { paths } = await api.storage();
  return paths.some(({ health, game_count }) => health.path === folder && game_count > 0)
    ? folder
    : null;
}

function useSave({ id, view, depot }: SectionProps, formRef: RefObject<HTMLFormElement | null>) {
  const client = useQueryClient();
  const settingsChanged = useSettingsChanged();
  const { drafts, setDraft, forget, forgetSent, setProblems } = useDrafts();
  const fields = view.settings.filter((field) => field.group === id);
  const changes = changesOf(fields, drafts);
  const depotField = DEPOT_FIELDS[id];
  const isDepotChanged = depotField !== undefined && depotField in drafts;

  const mutation = useMutation({
    mutationFn: async () => {
      setProblems([]);
      // The server's list first: public mode can need the proxy saved with it.
      if (changes.length > 0) {
        const left = id === "imports" ? await gamesLeftIn(leftFolder(view, drafts)) : null;
        const sent = left
          ? [...changes, { name: STORAGE_PATHS, value: withStorageFolder(view, left) }]
          : changes;
        client.setQueryData(keys.settingValues, await api.updateSettingValues(sent));
        // Storage folders being edited in the other section must keep it too.
        const typed = drafts[STORAGE_PATHS];
        if (left && typeof typed === "string") setDraft(STORAGE_PATHS, `${typed}\n${left}`);
        // These drafts are the ones of the moment it was sent.
        forgetSent(
          fields.map((field) => field.name),
          drafts,
        );
      }
      if (depotField && isDepotChanged) {
        const saved = await api.updateSettings({
          name: drafts[DEPOT_NAME]?.trim() || depot.name,
          access_mode: (drafts[ACCESS_MODE] as AccessMode | undefined) ?? depot.access_mode,
        });
        client.setQueryData(keys.settings, saved);
        forgetSent([depotField], drafts);
      }
    },
    onError: (error) => {
      if (!(error instanceof ApiError)) return;
      if (error.problems.length > 0) setProblems(error.problems);
      else if (error.code === "conflict" && depotField === ACCESS_MODE) {
        setProblems([{ name: ACCESS_MODE, reason: "conflict", message: error.message }]);
      }
    },
    onSettled: settingsChanged,
    // Typed keys are not kept once the page is left.
    gcTime: 0,
  });
  // Once the problems show, which can open the service that holds one.
  // biome-ignore lint/correctness/useExhaustiveDependencies: each refused save moves the focus, even with the same answer
  useEffect(() => {
    if (!mutation.isError) return;
    formRef.current
      ?.querySelector<HTMLElement>("[data-setting]:has([role=alert]) :is(input, textarea, button)")
      ?.focus();
  }, [mutation.isError, mutation.submittedAt]);
  const isNameMissing = id === "general" && (drafts[DEPOT_NAME] ?? depot.name).trim() === "";
  const count = changes.length + (isDepotChanged ? 1 : 0);
  return {
    ...mutation,
    count,
    canSave: count > 0 && !isNameMissing,
    discard: () => {
      forget([...fields.map((field) => field.name), ...(depotField ? [depotField] : [])]);
      mutation.reset();
    },
  };
}

function SaveBar({
  save,
  view,
  id,
}: {
  save: ReturnType<typeof useSave>;
  view: SettingsView;
  id: SettingGroup;
}) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const restart = useRestart();
  const isEdited = save.count > 0;
  const problems = save.error instanceof ApiError ? save.error.problems : [];
  // A setting of another section can be what is missing, such as the public address.
  const elsewhere = problems.flatMap((problem) => {
    const field = view.settings.find(({ name }) => name === problem.name);
    return field && field.group !== id ? [{ ...problem, field }] : [];
  });
  const isModeRefused =
    id === "access" && save.error instanceof ApiError && save.error.code === "conflict";
  const isMarked = problems.length > 0 || isModeRefused;
  return (
    <div
      className={cx(
        "flex flex-col gap-3 rounded-lg border px-6 py-4",
        isEdited
          ? "sticky bottom-4 z-10 border-border-strong bg-surface-raised shadow-overlay"
          : "border-border bg-surface",
      )}
    >
      {save.isError && (
        <div role="alert" className="reveal-in flex items-start gap-2 text-danger">
          <CircleAlert size={16} className="mt-0.5 shrink-0" aria-hidden />
          <div className="flex flex-col gap-1">
            <p>{isMarked ? t("settings-refused") : errorMessage(save.error)}</p>
            {elsewhere.map(({ name, message, field }) => (
              <p key={name}>
                <Link
                  to={`/settings/${field.group}`}
                  className="rounded-sm text-accent hover:underline"
                >
                  {field.label}
                </Link>{" "}
                {message}
              </p>
            ))}
          </div>
        </div>
      )}
      <div className="flex flex-wrap items-center justify-end gap-3">
        <p role="status" className="flex min-w-0 flex-1 items-center gap-2 text-fg-muted">
          {isEdited ? (
            t("settings-changed", { count: save.count })
          ) : save.isSuccess ? (
            <span className="reveal-in icon-land flex items-center gap-2">
              <CircleCheck size={16} className="shrink-0 text-success" aria-hidden />
              {t(restart.isNeeded ? "settings-saved-restart" : "settings-saved")}
            </span>
          ) : (
            t("settings-unchanged")
          )}
        </p>
        {!isEdited && save.isSuccess && restart.isNeeded && (
          <Button icon={RotateCw} onClick={restart.open}>
            {t("action-restart")}
          </Button>
        )}
        {isEdited && (
          <Button variant="ghost" disabled={save.isPending} onClick={save.discard}>
            {t("action-discard")}
          </Button>
        )}
        <Button
          type="submit"
          variant={isEdited ? "accent" : "secondary"}
          isLoading={save.isPending}
          disabled={!save.canSave}
        >
          {t("action-save")}
        </Button>
      </div>
    </div>
  );
}
