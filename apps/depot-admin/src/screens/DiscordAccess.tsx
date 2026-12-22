import type { BotLanguage } from "@patina/bindings/BotLanguage";
import type { DepotUser } from "@patina/bindings/DepotUser";
import type { DiscordAccessRequest } from "@patina/bindings/DiscordAccessRequest";
import type { DiscordBotSettings } from "@patina/bindings/DiscordBotSettings";
import type { DiscordBotStatus } from "@patina/bindings/DiscordBotStatus";
import {
  Button,
  EmptyState,
  ErrorState,
  Field,
  Input,
  MotionList,
  Select,
  Skeleton,
} from "@patina/ui";
import {
  type UseMutationResult,
  useMutation,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { Check, CircleCheck, LogIn, TriangleAlert, X } from "lucide-react";
import { useState } from "react";
import { Link } from "react-router";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const NEW_PERSON = "new";

/** Discord sign-in: how to set it up, and accounts waiting to be let in. */
export function DiscordAccess() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const discord = useQuery({ queryKey: keys.discord, queryFn: api.discord });
  const users = useQuery({ queryKey: keys.users, queryFn: api.users });

  return (
    <>
      <header>
        <h1 className="text-2xl font-semibold">{t("nav-discord")}</h1>
        <p className="text-fg-muted">{t("discord-description")}</p>
      </header>
      {(discord.isPending || users.isPending) && <Skeleton className="h-40" />}
      {(discord.isError || users.isError) && (
        <ErrorState
          title={t("discord-error")}
          message={errorMessage(discord.error ?? users.error)}
          action={
            <Button
              onClick={() => {
                void discord.refetch();
                void users.refetch();
              }}
            >
              {t("action-retry")}
            </Button>
          }
        />
      )}
      {discord.isSuccess && users.isSuccess && (
        <>
          <section className="flex flex-col gap-2 rounded-lg border border-border bg-surface p-6">
            <h2 className="text-lg font-semibold">{t("discord-setup")}</h2>
            {discord.data.is_configured ? (
              <>
                <p className="text-fg-muted">{t("discord-configured")}</p>
                <code className="select-all break-all rounded-sm bg-canvas p-2 text-sm">
                  {discord.data.redirect_url}
                </code>
              </>
            ) : (
              <p className="text-fg-muted">
                {t("discord-not-configured")} <OpenSettings />
              </p>
            )}
          </section>
          <MotionList
            items={discord.data.requests}
            itemKey={(request) => request.id}
            className="flex flex-col gap-6"
            isStaggered
            empty={<EmptyState icon={LogIn} title={t("discord-requests-empty")} />}
          >
            {(request) => <RequestCard request={request} users={users.data} />}
          </MotionList>
        </>
      )}
      <BotSection />
    </>
  );
}

function OpenSettings() {
  const { t } = useI18n();
  return (
    <Link to="/settings/discord" className="rounded-sm text-accent hover:underline">
      {t("discord-open-settings")}
    </Link>
  );
}

const CHANNELS = [
  "activity_channel",
  "played_together_channel",
  "new_games_channel",
  "requests_channel",
  "recaps_channel",
] as const;

/** The Discord bot: whether it runs, and where it posts. */
function BotSection() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const bot = useQuery({ queryKey: keys.discordBot, queryFn: api.discordBot });
  // Here and not in the form, which starts over with the saved settings: its
  // confirmation would go with it after a blink.
  const save = useMutation({
    mutationFn: api.updateDiscordBot,
    onSuccess: () => client.invalidateQueries({ queryKey: keys.discordBot }),
  });
  return (
    <section
      aria-labelledby="discord-bot"
      className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6"
    >
      <div className="flex flex-col gap-1">
        <h2 id="discord-bot" className="text-lg font-semibold">
          {t("discord-bot")}
        </h2>
        <p className="text-fg-muted">{t("discord-bot-description")}</p>
      </div>
      {bot.isPending && <Skeleton className="h-64" />}
      {bot.isError && (
        <ErrorState
          title={t("discord-bot-error")}
          message={errorMessage(bot.error)}
          action={<Button onClick={() => void bot.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {bot.isSuccess && !bot.data.is_configured && (
        <p className="fade-in text-fg-muted">
          {t("discord-bot-not-configured")} <OpenSettings />
        </p>
      )}
      {bot.isSuccess && bot.data.is_configured && (
        <BotForm key={JSON.stringify(bot.data.settings)} status={bot.data} save={save} />
      )}
    </section>
  );
}

function BotForm({
  status,
  save,
}: {
  status: DiscordBotStatus;
  save: UseMutationResult<void, Error, DiscordBotSettings>;
}) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const [settings, setSettings] = useState<DiscordBotSettings>(status.settings);
  // The confirmation goes as soon as the form says something else than what is saved.
  const isEdited = JSON.stringify(settings) !== JSON.stringify(status.settings);
  return (
    <form
      className="flex flex-col gap-4"
      onSubmit={(event) => {
        event.preventDefault();
        save.mutate(settings);
      }}
    >
      <p className="flex items-center gap-2" role="status">
        {status.is_connected ? (
          <CircleCheck size={16} className="text-success" aria-hidden />
        ) : (
          <TriangleAlert size={16} className="text-warning" aria-hidden />
        )}
        {t(status.is_connected ? "discord-bot-connected" : "discord-bot-disconnected")}
      </p>
      <Field label={t("discord-bot-language")}>
        {(id) => (
          <Select
            id={id}
            value={settings.language}
            onChange={(value) => setSettings({ ...settings, language: value as BotLanguage })}
            options={[
              { value: "en", label: t("discord-bot-language-en") },
              { value: "fr", label: t("discord-bot-language-fr") },
            ]}
          />
        )}
      </Field>
      {CHANNELS.map((channel) => (
        <Field
          key={channel}
          label={t(`discord-bot-${channel}`)}
          description={t("discord-bot-channel-hint")}
        >
          {(id) => (
            <Input
              id={id}
              inputMode="numeric"
              value={settings[channel] ?? ""}
              onChange={(event) =>
                setSettings({ ...settings, [channel]: event.target.value || null })
              }
            />
          )}
        </Field>
      ))}
      <p className="text-fg-muted text-sm">{t("discord-bot-privacy")}</p>
      <Button type="submit" variant="secondary" isLoading={save.isPending} className="self-start">
        {t("action-save")}
      </Button>
      {save.isSuccess && !isEdited && (
        <p role="status" className="reveal-in icon-land flex items-center gap-2">
          <CircleCheck size={16} className="text-success" aria-hidden />
          {t("discord-bot-saved")}
        </p>
      )}
      {save.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(save.error)}
        </p>
      )}
    </form>
  );
}

function RequestCard({ request, users }: { request: DiscordAccessRequest; users: DepotUser[] }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const [person, setPerson] = useState(NEW_PERSON);
  const [username, setUsername] = useState("");
  const refresh = () => {
    void client.invalidateQueries({ queryKey: keys.users });
    void client.invalidateQueries({ queryKey: keys.dashboard });
    // Busy until the list is up to date and the card leaves.
    return client.invalidateQueries({ queryKey: keys.discord });
  };
  const approve = useMutation({
    mutationFn: () =>
      api.approveDiscord(
        request.id,
        person === NEW_PERSON
          ? { user_id: null, username: username.trim() }
          : { user_id: Number(person), username: null },
      ),
    onSuccess: refresh,
  });
  const decline = useMutation({
    mutationFn: () => api.declineDiscord(request.id),
    onSuccess: refresh,
  });
  const options = [
    { value: NEW_PERSON, label: t("discord-new-person") },
    ...users
      .filter((user) => user.discord_name === null && !user.is_disabled)
      .map((user) => ({ value: String(user.id), label: user.display_name })),
  ];
  const canApprove = person !== NEW_PERSON || username.trim() !== "";
  const failure = approve.error ?? decline.error;

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6">
      <header>
        <h2 className="text-lg font-semibold">{request.discord_name}</h2>
        <p className="text-fg-muted">
          {t("discord-request-date", { date: formatDate(request.created_at, locale) })}
        </p>
      </header>
      <div className="flex flex-wrap items-end gap-4">
        <Field label={t("discord-link-to")}>
          {(id) => <Select id={id} options={options} value={person} onChange={setPerson} />}
        </Field>
        {person === NEW_PERSON && (
          <Field label={t("field-username")} className="reveal-in">
            {(id) => (
              <Input
                id={id}
                value={username}
                autoComplete="off"
                spellCheck={false}
                onChange={(event) => setUsername(event.target.value)}
              />
            )}
          </Field>
        )}
      </div>
      <div className="flex flex-wrap gap-3">
        <Button
          icon={Check}
          isLoading={approve.isPending}
          disabled={!canApprove}
          onClick={() => approve.mutate()}
        >
          {t("action-let-in")}
        </Button>
        <Button
          variant="ghost"
          icon={X}
          isLoading={decline.isPending}
          onClick={() => decline.mutate()}
        >
          {t("action-decline")}
        </Button>
      </div>
      {failure && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(failure)}
        </p>
      )}
    </section>
  );
}
