import { Field, Input } from "@patina/ui";
import { LoaderCircle } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../i18n/I18n";
import { Command } from "./Command";

/** What the server accepts as a username, which also keeps the command one word per part. */
const USERNAME = /^[A-Za-z0-9._-]{2,32}$/;
const DEFAULT_USERNAME = "owner";

/**
 * Shown in place of the sign-in form while no owner account exists. It is
 * made from the server's command line only: whoever finds this page first must
 * not be able to claim the Depot.
 */
export function CreateOwner() {
  const { t } = useI18n();
  const [username, setUsername] = useState(DEFAULT_USERNAME);
  const isValid = USERNAME.test(username);
  const command = `patina-depot owner set ${isValid ? username : DEFAULT_USERNAME}`;
  return (
    <>
      <div className="flex flex-col gap-1">
        <h2 className="text-lg font-semibold">{t("owner-title")}</h2>
        <p className="text-fg-muted">{t("owner-description")}</p>
      </div>
      <Field label={t("field-username")}>
        {(id) => (
          <Input
            id={id}
            autoComplete="off"
            autoCapitalize="none"
            spellCheck={false}
            value={username}
            aria-invalid={!isValid}
            onChange={(event) => setUsername(event.target.value.trim())}
          />
        )}
      </Field>
      {!isValid && <p className="reveal-in text-danger">{t("owner-username-rule")}</p>}
      <Command label={t("owner-with-docker")} command={`docker compose exec depot ${command}`} />
      <Command
        label={t("owner-without-docker")}
        help={t("owner-without-docker-help")}
        command={command}
      />
      <p className="text-fg-muted">{t("owner-password-help")}</p>
      <p
        role="status"
        className="flex items-center gap-2 border-border border-t pt-4 text-fg-muted"
      >
        <LoaderCircle size={16} className="shrink-0 animate-spin" aria-hidden />
        {t("owner-waiting")}
      </p>
    </>
  );
}
