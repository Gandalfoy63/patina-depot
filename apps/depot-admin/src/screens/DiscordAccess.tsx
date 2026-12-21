import type { DepotUser } from "@patina/bindings/DepotUser";
import type { DiscordAccessRequest } from "@patina/bindings/DiscordAccessRequest";
import { Button, EmptyState, ErrorState, Field, Input, Select, Skeleton } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Check, LogIn, X } from "lucide-react";
import { useState } from "react";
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
              <p className="text-fg-muted">{t("discord-not-configured")}</p>
            )}
          </section>
          {discord.data.requests.length === 0 ? (
            <EmptyState icon={LogIn} title={t("discord-requests-empty")} />
          ) : (
            discord.data.requests.map((request) => (
              <RequestCard key={request.id} request={request} users={users.data} />
            ))
          )}
        </>
      )}
    </>
  );
}

function RequestCard({ request, users }: { request: DiscordAccessRequest; users: DepotUser[] }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const [person, setPerson] = useState(NEW_PERSON);
  const [username, setUsername] = useState("");
  const refresh = () => {
    void client.invalidateQueries({ queryKey: keys.discord });
    void client.invalidateQueries({ queryKey: keys.users });
    void client.invalidateQueries({ queryKey: keys.dashboard });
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
          <Field label={t("field-username")}>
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
        <p role="alert" className="text-danger">
          {errorMessage(failure)}
        </p>
      )}
    </section>
  );
}
