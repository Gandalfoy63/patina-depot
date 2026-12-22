import type { ChallengeGoal } from "@patina/bindings/ChallengeGoal";
import type { DepotChallenge } from "@patina/bindings/DepotChallenge";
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
import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { Flag, Trash2 } from "lucide-react";
import { useState } from "react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { formatDate } from "../lib/format";
import { keys, useErrorMessage } from "../lib/queries";

const SKELETON_ROWS = 2;
const MAX_TITLE_CHARACTERS = 100;
const SECONDS_PER_DAY = 86_400;
const LENGTH_DAYS = [1, 3, 7, 14, 30, 90] as const;
const DEFAULT_LENGTH_DAYS = 7;
type OwnerGoalKind = Extract<ChallengeGoal["kind"], "beat_game" | "most_playtime">;
const GOAL_KINDS: OwnerGoalKind[] = ["beat_game", "most_playtime"];

/** Challenges for everyone on the Depot. Players see the results; the owner sets them. */
export function Challenges() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const challenges = useQuery({ queryKey: keys.challenges, queryFn: api.challenges });
  return (
    <>
      <header>
        <h1 className="text-2xl font-semibold">{t("nav-challenges")}</h1>
        <p className="text-fg-muted">{t("challenges-description")}</p>
      </header>
      <NewChallengeForm />
      {challenges.isPending && (
        <div className="flex flex-col gap-4">
          {Array.from({ length: SKELETON_ROWS }, (_, index) => (
            // biome-ignore lint/suspicious/noArrayIndexKey: fixed placeholders
            <Skeleton key={index} className="h-20" />
          ))}
        </div>
      )}
      {challenges.isError && (
        <ErrorState
          title={t("challenges-error")}
          message={errorMessage(challenges.error)}
          action={<Button onClick={() => void challenges.refetch()}>{t("action-retry")}</Button>}
        />
      )}
      {challenges.isSuccess && (
        <MotionList
          items={challenges.data}
          itemKey={(challenge) => challenge.id}
          className="flex flex-col gap-6"
          isStaggered
          empty={<EmptyState icon={Flag} title={t("challenges-empty")} />}
        >
          {(challenge) => <ChallengeRow challenge={challenge} />}
        </MotionList>
      )}
    </>
  );
}

function ChallengeRow({ challenge }: { challenge: DepotChallenge }) {
  const { t, locale } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const remove = useMutation({
    mutationFn: () => api.deleteChallenge(challenge.id),
    onSuccess: () => client.invalidateQueries({ queryKey: keys.challenges }),
  });
  const goal =
    challenge.goal.kind === "beat_game"
      ? t("challenge-goal-beat", { title: challenge.goal.game.title })
      : challenge.goal.kind === "most_playtime"
        ? challenge.goal.game
          ? t("challenge-goal-playtime-game", { title: challenge.goal.game.title })
          : t("challenge-goal-playtime")
        : t("challenge-goal-unlock", {
            achievement: challenge.goal.title,
            title: challenge.goal.game.title,
          });
  return (
    <section className="flex items-start gap-4 rounded-lg border border-border bg-surface p-6">
      <div className="flex-1">
        <h2 className="text-lg font-semibold">{challenge.title}</h2>
        <p className="text-fg-muted">{goal}</p>
        <p className="text-fg-muted">
          {t("challenge-window", {
            start: formatDate(challenge.starts_at, locale),
            end: formatDate(challenge.ends_at, locale),
          })}
        </p>
        {remove.isError && (
          <p role="alert" className="reveal-in text-danger">
            {errorMessage(remove.error)}
          </p>
        )}
      </div>
      <Button
        variant="ghost"
        icon={Trash2}
        isLoading={remove.isPending}
        onClick={() => remove.mutate()}
      >
        {t("action-delete")}
      </Button>
    </section>
  );
}

function NewChallengeForm() {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const games = useQuery({ queryKey: keys.challengeGames, queryFn: api.challengeGames });
  const [title, setTitle] = useState("");
  const [kind, setKind] = useState<OwnerGoalKind>("most_playtime");
  const [gameKey, setGameKey] = useState("");
  const [days, setDays] = useState(String(DEFAULT_LENGTH_DAYS));
  const game = games.data?.find((candidate) => candidate.game_key === gameKey) ?? null;
  const goal: ChallengeGoal | null =
    kind === "most_playtime" ? { kind, game } : game ? { kind, game } : null;
  const create = useMutation({
    mutationFn: () => {
      if (!goal) throw new Error("missing goal");
      const startsAt = Math.floor(Date.now() / 1000);
      return api.createChallenge({
        title,
        goal,
        starts_at: startsAt,
        ends_at: startsAt + Number(days) * SECONDS_PER_DAY,
      });
    },
    onSuccess: () => {
      setTitle("");
      setGameKey("");
      return client.invalidateQueries({ queryKey: keys.challenges });
    },
  });
  return (
    <form
      className="flex flex-col gap-4 rounded-lg border border-border bg-surface p-6"
      onSubmit={(event) => {
        event.preventDefault();
        if (goal && title.trim() !== "") create.mutate();
      }}
    >
      <h2 className="text-lg font-semibold">{t("challenges-new")}</h2>
      <Field label={t("field-challenge-title")}>
        {(id) => (
          <Input
            id={id}
            value={title}
            maxLength={MAX_TITLE_CHARACTERS}
            onChange={(event) => setTitle(event.target.value)}
          />
        )}
      </Field>
      <div className="grid grid-cols-3 gap-4">
        <Field label={t("field-challenge-goal")}>
          {(id) => (
            <Select
              id={id}
              value={kind}
              onChange={(value) => setKind(value as OwnerGoalKind)}
              options={GOAL_KINDS.map((id) => ({ value: id, label: t(`challenge-kind-${id}`) }))}
            />
          )}
        </Field>
        <Field label={t("field-challenge-game")}>
          {(id) => (
            <Select
              id={id}
              value={gameKey}
              onChange={setGameKey}
              disabled={!games.isSuccess}
              options={[
                {
                  value: "",
                  label:
                    kind === "most_playtime" ? t("challenge-any-game") : t("challenge-pick-game"),
                },
                ...(games.data ?? []).map((candidate) => ({
                  value: candidate.game_key,
                  label: candidate.title,
                })),
              ]}
            />
          )}
        </Field>
        <Field label={t("field-challenge-length")}>
          {(id) => (
            <Select
              id={id}
              value={days}
              onChange={setDays}
              options={LENGTH_DAYS.map((count) => ({
                value: String(count),
                label: t("challenge-days", { count }),
              }))}
            />
          )}
        </Field>
      </div>
      {games.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(games.error)}
        </p>
      )}
      {create.isError && (
        <p role="alert" className="reveal-in text-danger">
          {errorMessage(create.error)}
        </p>
      )}
      <Button
        type="submit"
        className="self-start"
        icon={Flag}
        isLoading={create.isPending}
        disabled={!goal || title.trim() === ""}
      >
        {t("action-start-challenge")}
      </Button>
    </form>
  );
}
