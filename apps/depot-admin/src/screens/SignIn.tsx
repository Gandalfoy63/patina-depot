import { Button, DepotLogo, ErrorState, Field, Input } from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { LogIn } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useI18n } from "../i18n/I18n";
import { ApiError, api, setCsrfToken } from "../lib/api";
import { keys, useErrorMessage } from "../lib/queries";
import { CreateOwner } from "./CreateOwner";

/** While there is no owner, how often to look whether the command was run. */
const OWNER_REFRESH_MS = 3_000;

/** Shown when there is no session. `error` is set when the Depot could not be asked. */
export function SignIn({ error }: { error: Error | null }) {
  const { t } = useI18n();
  const client = useQueryClient();
  const errorMessage = useErrorMessage();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  // Without an answer the form shows as usual: it only helps with a new Depot.
  const owner = useQuery({
    queryKey: keys.owner,
    queryFn: api.owner,
    retry: false,
    refetchInterval: (query) => (query.state.data?.has_owner === false ? OWNER_REFRESH_MS : false),
  });
  const signIn = useMutation({
    mutationFn: () => api.signIn(username.trim(), password),
    onSuccess: (session) => {
      setPassword("");
      setCsrfToken(session.csrf_token);
      client.setQueryData(keys.session, session);
    },
    onError: () => setPassword(""),
  });

  if (error && !(error instanceof ApiError && error.code === "unauthorized")) {
    return (
      <ErrorState
        className="h-full"
        title={t("sign-in-unreachable")}
        message={errorMessage(error)}
        action={
          <Button onClick={() => void client.invalidateQueries({ queryKey: keys.session })}>
            {t("action-retry")}
          </Button>
        }
      />
    );
  }

  if (owner.isPending) return <div className="h-full bg-canvas" aria-busy />;
  if (owner.data?.has_owner === false) {
    return (
      <main className="flex min-h-full items-center justify-center p-6">
        <div className="fade-in flex w-full max-w-lg flex-col gap-6 rounded-lg border border-border bg-surface p-8">
          <h1 aria-label={t("sign-in-title")}>
            <DepotLogo size={48} />
          </h1>
          <CreateOwner />
        </div>
      </main>
    );
  }

  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!username.trim() || !password) return;
    signIn.mutate();
  };

  return (
    <main className="list-in flex h-full items-center justify-center p-6">
      <form
        onSubmit={submit}
        className="flex w-full max-w-sm flex-col gap-6 rounded-lg border border-border bg-surface p-8"
      >
        {/* The logo spells the name: the front cartridge is its P. */}
        <div className="flex flex-col gap-4">
          <h1 aria-label={t("sign-in-title")}>
            <DepotLogo size={48} />
          </h1>
          <p className="text-fg-muted">{t("sign-in-description")}</p>
        </div>
        <Field label={t("field-username")}>
          {(id) => (
            <Input
              id={id}
              autoComplete="username"
              autoFocus
              value={username}
              onChange={(event) => setUsername(event.target.value)}
            />
          )}
        </Field>
        <Field label={t("field-password")}>
          {(id) => (
            <Input
              id={id}
              type="password"
              autoComplete="current-password"
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          )}
        </Field>
        {signIn.isError && (
          <p role="alert" className="reveal-in text-danger">
            {signIn.error instanceof ApiError && signIn.error.code === "unauthorized"
              ? t("sign-in-refused")
              : errorMessage(signIn.error)}
          </p>
        )}
        <Button
          type="submit"
          icon={LogIn}
          isLoading={signIn.isPending}
          disabled={!username.trim() || !password}
        >
          {t("action-sign-in")}
        </Button>
      </form>
    </main>
  );
}
