import type { ClientKeySummary } from "@patina/bindings/ClientKeySummary";
import type { KeyQuota } from "@patina/bindings/KeyQuota";
import type { QuotaPeriod } from "@patina/bindings/QuotaPeriod";
import { Button, Dialog, Field, Input, Select } from "@patina/ui";
import { useMutation, useQueryClient } from "@tanstack/react-query";
import { useState } from "react";
import { useI18n } from "../i18n/I18n";
import { api } from "../lib/api";
import { keys, useErrorMessage } from "../lib/queries";

const BYTES_PER_GB = 1_000_000_000;
const MIN_GB = 0.01;
const DEFAULT_GB = "50";
const NO_LIMIT = "none";
const PERIODS: QuotaPeriod[] = ["day", "month"];

/** Sets how much one key may download a day or a month; applies at once. */
export function KeyQuotaDialog({
  apiKey,
  onClose,
}: {
  apiKey: ClientKeySummary;
  onClose: () => void;
}) {
  const { t } = useI18n();
  const errorMessage = useErrorMessage();
  const client = useQueryClient();
  const [period, setPeriod] = useState<QuotaPeriod | typeof NO_LIMIT>(
    apiKey.quota?.period ?? NO_LIMIT,
  );
  const [gigabytes, setGigabytes] = useState(
    apiKey.quota ? String(apiKey.quota.bytes / BYTES_PER_GB) : DEFAULT_GB,
  );
  const amount = Number(gigabytes.replace(",", "."));
  const isAmountValid = Number.isFinite(amount) && amount >= MIN_GB;
  const save = useMutation({
    mutationFn: () => {
      const quota: KeyQuota | null =
        period === NO_LIMIT ? null : { bytes: Math.round(amount * BYTES_PER_GB), period };
      return api.setKeyQuota(apiKey.id, quota);
    },
    onSuccess: () => {
      void client.invalidateQueries({ queryKey: keys.users });
      onClose();
    },
  });
  const options = [
    { value: NO_LIMIT, label: t("quota-none") },
    ...PERIODS.map((value) => ({ value, label: t(`quota-period-${value}`) })),
  ];
  return (
    <Dialog
      isOpen
      title={t("quota-title", { label: apiKey.label })}
      closeLabel={t("action-close")}
      onClose={onClose}
      footer={
        <Button
          isLoading={save.isPending}
          disabled={period !== NO_LIMIT && !isAmountValid}
          onClick={() => save.mutate()}
        >
          {t("action-save")}
        </Button>
      }
    >
      <div className="flex flex-col gap-4">
        <p className="text-fg-muted">{t("quota-help")}</p>
        <Field label={t("quota-period")}>
          {(id) => (
            <Select
              id={id}
              data-autofocus
              options={options}
              value={period}
              onChange={(value) => setPeriod(value as QuotaPeriod | typeof NO_LIMIT)}
            />
          )}
        </Field>
        {period !== NO_LIMIT && (
          <Field label={t("quota-amount")} className="reveal-in">
            {(id) => (
              <Input
                id={id}
                value={gigabytes}
                inputMode="decimal"
                className="w-40"
                onChange={(event) => setGigabytes(event.target.value)}
              />
            )}
          </Field>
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
