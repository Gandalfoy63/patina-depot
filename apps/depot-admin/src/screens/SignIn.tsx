import { Button, DepotLogo, ErrorState, Field, Input } from "@patina/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { LogIn } from "lucide-react";
import { type FormEvent, useState } from "react";
import { useI18n } from "../i18n/I18n";
import { ApiError, api, setCsrfToken } from "../lib/api";
import { keys, useErrorMessage } from "../lib/queries";

/** Shown when there is no session. `error` is set when the Depot could not be asked. */
export function SignIn({ error }: { error: Error | null }) {
  const { t } = useI18n();
  const client = useQueryClient();
  const errorMessage = useErrorMessage();
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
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
        <div className="flex items-center gap-3">
          <DepotLogo variant="mark" size={56} />
          <div>
            <h1 className="text-xl font-semibold">{t("sign-in-title")}</h1>
            <p className="text-fg-muted">{t("sign-in-description")}</p>
          </div>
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
