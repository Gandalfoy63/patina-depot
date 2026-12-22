import type { ClientKeySummary } from "@patina/bindings/ClientKeySummary";
import type { CreatedKey } from "@patina/bindings/CreatedKey";
import type { DepotUser } from "@patina/bindings/DepotUser";
import {
  Badge,
  Button,
  Checkbox,
  Dialog,
  EmptyState,
  ErrorState,
  Field,
  Input,
  MotionList,
  QrCode,
  Skeleton,
  Switch,
} from "@patina/ui";
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  Ban,
  Check,
  Copy,
  Gauge,
  KeyRound,
  Lock,
  MessageSquare,
  MessageSquareOff,
  Trash2,
  UserPlus,
  Users as UsersIcon,
} from "lucide-react";
import { type FormEvent, useState } from "react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatBytes, formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";
import { KeyQuotaDialog } from "./KeyQuotaDialog";

const SKELETON_ROWS = 3;

function useRefreshUsers() {
  const client = useQueryClient();
  return () => {
    void client.invalidateQueries({ queryKey: keys.users });
    void client.invalidateQueries({ queryKey: keys.dashboard });
  };
}

export function Users() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const users = useQuery({ queryKey: keys.users, queryFn: api.users });
  const [isAdding, setIsAdding] = useState(false);

  return (
    <>
      <header className="flex items-center justify-between gap-4">
        <div>
          <h1 className="text-2xl font-semibold">{t("nav-users")}</h1>
          <p className="text-fg-muted">{t("users-description")}</p>
        </div>
        <Button icon={UserPlus} onClick={() => setIsAdding(true)}>
          {t("action-add-user")}
        </Button>
      </header>
      {users.isPending && (
        <div className="flex flex-col gap-4">
          {Array.from({ length: SKELETON_ROWS }, (_, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
            <Skeleton key={index} className="h-40" />
          ))}
        </div>
      )}
      {users.isError && (
        <ErrorState
          title={t("users-error")}
          message={errorMessage(users.error)}
          action={<Button onClick={() => void users.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {users.isSuccess && users.data.length === 0 && (
        <EmptyState
          icon={UsersIcon}
          title={t("users-empty")}
          description={t("users-empty-help")}
          action={
            <Button icon={UserPlus} onClick={() => setIsAdding(true)}>
              {t("action-add-user")}
            </Button>
          }
        />
      )}
      {users.isSuccess && (
        <MotionList
          items={users.data}
          itemKey={(user) => user.id}
          className="flex flex-col gap-6"
          isStaggered
        >
          {(user) => <UserCard user={user} />}
        </MotionList>
      )}
      {isAdding && <AddUserDialog onClose={() => setIsAdding(false)} />}
    </>
  );
}

function AddUserDialog({ onClose }: { onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshUsers();
  const [username, setUsername] = useState("");
  const [displayName, setDisplayName] = useState("");
  const create = useMutation({
    mutationFn: () => api.createUser(username.trim(), displayName.trim() || username.trim()),
    onSuccess: () => {
      refresh();
      onClose();
    },
  });
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (username.trim()) create.mutate();
  };
  return (
    <Dialog
      isOpen
      title={t("add-user-title")}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            icon={UserPlus}
            isLoading={create.isPending}
            disabled={!username.trim()}
            onClick={() => create.mutate()}
          >
            {t("action-add-user")}
          </Button>
        </>
      }
    >
      <form onSubmit={submit} className="flex flex-col gap-4">
        <Field label={t("field-username")} description={t("field-username-help")}>
          {(id) => (
            <Input
              id={id}
              autoComplete="off"
              value={username}
              onChange={(event) => setUsername(event.target.value)}
            />
          )}
        </Field>
        <Field label={t("field-display-name")}>
          {(id) => (
            <Input
              id={id}
              autoComplete="off"
              value={displayName}
              placeholder={username}
              onChange={(event) => setDisplayName(event.target.value)}
            />
          )}
        </Field>
        {create.isError && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(create.error)}
          </p>
        )}
        <button type="submit" hidden aria-hidden tabIndex={-1} />
      </form>
    </Dialog>
  );
}

/** Mute lengths the owner picks from: an hour, a day, a week. */
const MUTE_HOURS = [1, 24, 168];

function UserCard({ user }: { user: DepotUser }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshUsers();
  const [isAddingKey, setIsAddingKey] = useState(false);
  const [isEditingAccess, setIsEditingAccess] = useState(false);
  const [isDeleting, setIsDeleting] = useState(false);
  const [quotaKey, setQuotaKey] = useState<ClientKeySummary | null>(null);
  const toggle = useMutation({
    mutationFn: () => api.updateUser(user.id, { is_disabled: !user.is_disabled }),
    onSuccess: refresh,
  });
  const alerts = useMutation({
    mutationFn: (receivesAlerts: boolean) =>
      api.updateUser(user.id, { receives_alerts: receivesAlerts }),
    onSuccess: refresh,
  });
  const revoke = useMutation({ mutationFn: api.revokeKey, onSuccess: refresh });
  const keyChat = useMutation({
    mutationFn: ({ keyId, canChat }: { keyId: number; canChat: boolean }) =>
      api.setKeyChat(keyId, canChat),
    onSuccess: refresh,
  });
  const mute = useMutation({
    mutationFn: (hours: number) => api.updateUser(user.id, { mute_chat_hours: hours }),
    onSuccess: refresh,
  });
  const unlinkDiscord = useMutation({
    mutationFn: () => api.unlinkDiscord(user.id),
    onSuccess: refresh,
  });
  const activeKeys = user.keys.filter((key) => key.revoked_at === null);
  const failure =
    toggle.error ??
    alerts.error ??
    revoke.error ??
    keyChat.error ??
    mute.error ??
    unlinkDiscord.error;

  return (
    <section className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6">
      <header className="flex items-start gap-4">
        <div className="flex min-w-0 flex-1 flex-col">
          <h2 className="truncate text-lg font-semibold">{user.display_name}</h2>
          <p className="text-fg-muted">
            {user.username} ·{" "}
            {user.can_see_all_games
              ? t("access-all-games")
              : t("access-some-games", { count: user.game_ids.length })}
          </p>
        </div>
        {user.is_disabled && (
          <Badge tone="danger" icon={Ban} className="land-in">
            {t("user-disabled")}
          </Badge>
        )}
        <Button size="sm" icon={Lock} onClick={() => setIsEditingAccess(true)}>
          {t("action-edit-access")}
        </Button>
        <Button size="sm" isLoading={toggle.isPending} onClick={() => toggle.mutate()}>
          {user.is_disabled ? t("action-enable") : t("action-disable")}
        </Button>
        <Button size="sm" variant="danger" icon={Trash2} onClick={() => setIsDeleting(true)}>
          {t("action-delete")}
        </Button>
      </header>
      <Switch
        label={t("user-receives-alerts")}
        description={t("user-receives-alerts-help")}
        checked={user.receives_alerts}
        disabled={alerts.isPending}
        onChange={(checked) => alerts.mutate(checked)}
      />
      <div className="flex flex-wrap items-center justify-between gap-4">
        <div className="flex flex-col gap-1">
          <span className="font-semibold">{t("user-chat")}</span>
          <span className="text-fg-muted">
            {user.chat_muted_until
              ? t("user-chat-muted-until", { date: formatDate(user.chat_muted_until, locale) })
              : t("user-chat-help")}
          </span>
        </div>
        {user.chat_muted_until ? (
          <Button
            size="sm"
            className="fade-in"
            isLoading={mute.isPending}
            onClick={() => mute.mutate(0)}
          >
            {t("action-unmute")}
          </Button>
        ) : (
          <div className="fade-in flex gap-2">
            {MUTE_HOURS.map((hours) => (
              <Button
                key={hours}
                size="sm"
                isLoading={mute.isPending && mute.variables === hours}
                disabled={mute.isPending}
                onClick={() => mute.mutate(hours)}
              >
                {t("action-mute-hours", { hours })}
              </Button>
            ))}
          </div>
        )}
      </div>
      {user.discord_name && (
        <div className="flex flex-wrap items-center justify-between gap-4">
          <div className="flex flex-col gap-1">
            <span className="font-semibold">{t("user-discord")}</span>
            <span className="text-fg-muted">
              {t("user-discord-linked", { name: user.discord_name })}
            </span>
          </div>
          <Button
            size="sm"
            isLoading={unlinkDiscord.isPending}
            onClick={() => unlinkDiscord.mutate()}
          >
            {t("action-unlink-discord")}
          </Button>
        </div>
      )}
      <div className="flex flex-col gap-2">
        <div className="flex items-center justify-between">
          <h3 className="font-semibold">{t("keys-title")}</h3>
          <Button size="sm" icon={KeyRound} onClick={() => setIsAddingKey(true)}>
            {t("action-create-key")}
          </Button>
        </div>
        <MotionList
          as="ul"
          items={activeKeys}
          itemKey={(key) => key.id}
          className="flex flex-col divide-y divide-border rounded-md border border-border"
          empty={<p className="fade-in text-fg-muted">{t("keys-empty")}</p>}
        >
          {(key) => (
            <li className="flex items-center gap-4 px-4 py-2">
              <KeyRound size={16} className="text-fg-muted" aria-hidden />
              <span className="flex-1 truncate">{key.label}</span>
              <span className="text-fg-muted">
                {key.last_seen_at
                  ? t("key-last-seen", { date: formatDate(key.last_seen_at, locale) })
                  : t("key-never-used")}
              </span>
              <span className="text-fg-muted tabular-nums">
                {key.quota
                  ? t(`key-quota-${key.quota.period}`, {
                      used: formatBytes(key.used_bytes, locale),
                      total: formatBytes(key.quota.bytes, locale),
                    })
                  : t("key-usage-month", { used: formatBytes(key.used_bytes, locale) })}
              </span>
              <Button size="sm" variant="ghost" icon={Gauge} onClick={() => setQuotaKey(key)}>
                {t("action-set-quota")}
              </Button>
              <Button
                size="sm"
                variant="ghost"
                icon={key.can_chat ? MessageSquareOff : MessageSquare}
                isLoading={keyChat.isPending && keyChat.variables?.keyId === key.id}
                onClick={() => keyChat.mutate({ keyId: key.id, canChat: !key.can_chat })}
              >
                {key.can_chat ? t("action-turn-chat-off") : t("action-turn-chat-on")}
              </Button>
              <Button
                size="sm"
                variant="danger"
                isLoading={revoke.isPending && revoke.variables === key.id}
                onClick={() => revoke.mutate(key.id)}
              >
                {t("action-revoke")}
              </Button>
            </li>
          )}
        </MotionList>
      </div>
      {failure && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(failure)}
        </p>
      )}
      {isAddingKey && <CreateKeyDialog user={user} onClose={() => setIsAddingKey(false)} />}
      {isEditingAccess && <AccessDialog user={user} onClose={() => setIsEditingAccess(false)} />}
      {isDeleting && <DeleteUserDialog user={user} onClose={() => setIsDeleting(false)} />}
      {quotaKey && <KeyQuotaDialog apiKey={quotaKey} onClose={() => setQuotaKey(null)} />}
    </section>
  );
}

/** Creates a key and shows its link once: the Depot keeps only a hash. */
function CreateKeyDialog({ user, onClose }: { user: DepotUser; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshUsers();
  const [label, setLabel] = useState("");
  const [created, setCreated] = useState<CreatedKey | null>(null);
  const [isCopied, setIsCopied] = useState(false);
  const create = useMutation({
    mutationFn: () => api.createKey(user.id, label.trim()),
    onSuccess: (key) => {
      setCreated(key);
      refresh();
    },
  });
  const copy = async () => {
    if (!created) return;
    try {
      await navigator.clipboard.writeText(created.link);
      setIsCopied(true);
    } catch {
      setIsCopied(false);
    }
  };
  const close = () => {
    // Drop the secret from memory as soon as the dialog closes.
    setCreated(null);
    onClose();
  };

  if (created) {
    return (
      // A new dialog, not the form's: it takes focus again, on Done.
      <Dialog
        key="created"
        isOpen
        size="lg"
        title={t("key-created-title")}
        closeLabel={t("action-close")}
        onClose={close}
        footer={
          <Button data-autofocus onClick={close}>
            {t("action-done")}
          </Button>
        }
      >
        <div className="flex flex-col gap-4">
          <p>{t("key-created-description", { name: user.display_name })}</p>
          <Field label={t("field-link")}>
            {(id) => (
              <div className="flex gap-2">
                <Input
                  id={id}
                  readOnly
                  value={created.link}
                  className="font-mono text-xs"
                  onFocus={(event) => event.target.select()}
                />
                {/* Wide enough for both labels, so the field beside it does not move. */}
                <Button
                  icon={isCopied ? Check : Copy}
                  className={isCopied ? "icon-land min-w-28" : "min-w-28"}
                  onClick={() => void copy()}
                >
                  {isCopied ? t("action-copied") : t("action-copy")}
                </Button>
              </div>
            )}
          </Field>
          <div className="flex flex-col items-center gap-2">
            <QrCode value={created.link} label={t("key-created-qr")} />
            <p className="text-fg-muted text-sm">{t("key-created-qr-hint")}</p>
          </div>
          <p className="text-warning">{t("key-created-once")}</p>
        </div>
      </Dialog>
    );
  }

  return (
    <Dialog
      isOpen
      title={t("create-key-title", { name: user.display_name })}
      closeLabel={t("action-close")}
      onClose={close}
      footer={
        <>
          <Button variant="ghost" onClick={close}>
            {t("action-cancel")}
          </Button>
          <Button
            icon={KeyRound}
            isLoading={create.isPending}
            disabled={!label.trim()}
            onClick={() => create.mutate()}
          >
            {t("action-create-key")}
          </Button>
        </>
      }
    >
      <form
        className="flex flex-col gap-4"
        onSubmit={(event) => {
          event.preventDefault();
          if (label.trim()) create.mutate();
        }}
      >
        <Field label={t("field-key-label")} description={t("field-key-label-help")}>
          {(id) => (
            <Input
              id={id}
              autoComplete="off"
              value={label}
              onChange={(event) => setLabel(event.target.value)}
            />
          )}
        </Field>
        {create.isError && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(create.error)}
          </p>
        )}
        <button type="submit" hidden aria-hidden tabIndex={-1} />
      </form>
    </Dialog>
  );
}

function AccessDialog({ user, onClose }: { user: DepotUser; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshUsers();
  const games = useQuery({ queryKey: keys.games, queryFn: api.games });
  const [canSeeAll, setCanSeeAll] = useState(user.can_see_all_games);
  const [selected, setSelected] = useState(() => new Set(user.game_ids));
  const save = useMutation({
    mutationFn: () => api.setAccess(user.id, canSeeAll, canSeeAll ? [] : [...selected]),
    onSuccess: () => {
      refresh();
      onClose();
    },
  });
  const toggleGame = (gameId: string, isChecked: boolean) =>
    setSelected((current) => {
      const next = new Set(current);
      if (isChecked) next.add(gameId);
      else next.delete(gameId);
      return next;
    });

  return (
    <Dialog
      isOpen
      size="lg"
      title={t("access-title", { name: user.display_name })}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button data-autofocus isLoading={save.isPending} onClick={() => save.mutate()}>
            {t("action-save")}
          </Button>
        </>
      }
    >
      <div className="flex flex-col gap-4">
        <Switch
          label={t("access-all-games-label")}
          description={t("access-all-games-help")}
          checked={canSeeAll}
          onChange={setCanSeeAll}
        />
        {!canSeeAll && games.isPending && <Skeleton className="h-40" />}
        {!canSeeAll && games.isError && (
          <p className="fade-in text-danger">{errorMessage(games.error)}</p>
        )}
        {!canSeeAll && games.isSuccess && games.data.length === 0 && (
          <p className="fade-in text-fg-muted">{t("games-empty")}</p>
        )}
        {!canSeeAll && games.isSuccess && games.data.length > 0 && (
          <ul className="fade-in flex max-h-80 flex-col gap-2 overflow-y-auto">
            {/* Access is per game: one entry for all of a game's builds. */}
            {games.data
              .filter((game) => game.is_current_build)
              .map((game) => (
                <li key={game.family_id}>
                  <Checkbox
                    label={game.title}
                    description={t(`platform-${game.platform}`)}
                    checked={selected.has(game.family_id)}
                    onChange={(isChecked) => toggleGame(game.family_id, isChecked)}
                  />
                </li>
              ))}
          </ul>
        )}
        {save.isError && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(save.error)}
          </p>
        )}
      </div>
    </Dialog>
  );
}

function DeleteUserDialog({ user, onClose }: { user: DepotUser; onClose: () => void }) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const refresh = useRefreshUsers();
  const remove = useMutation({
    mutationFn: () => api.deleteUser(user.id),
    onSuccess: () => {
      refresh();
      onClose();
    },
  });
  return (
    <Dialog
      isOpen
      title={t("delete-user-title", { name: user.display_name })}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <>
          <Button variant="ghost" data-autofocus onClick={onClose}>
            {t("action-cancel")}
          </Button>
          <Button
            variant="danger"
            icon={Trash2}
            isLoading={remove.isPending}
            onClick={() => remove.mutate()}
          >
            {t("action-delete")}
          </Button>
        </>
      }
    >
      <p>{t("delete-user-description")}</p>
      {remove.isError && (
        <p role="alert" className="reveal-in mt-4 text-danger">
          {errorMessage(remove.error)}
        </p>
      )}
    </Dialog>
  );
}
