import type { DiskItem } from "@patina/bindings/DiskItem";
import { useI18n } from "../../i18n/I18n";
import { formatBytes } from "../../lib/format";
import { lastName } from "./disk";

/** What an item is called on the disk, where it lies and what it seems to be. */
export function ItemName({ item }: { item: DiskItem }) {
  const { t, locale } = useI18n();
  const { guess } = item;
  const details = [
    item.kind === "game" ? null : t(`disk-kind-${item.kind}`),
    guess.platform ? t(`platform-${guess.platform}`) : null,
    item.goes_with ? t("disk-goes-with", { title: item.goes_with }) : null,
    formatBytes(item.size_bytes, locale),
  ].filter((detail) => detail !== null);
  return (
    <div className="flex min-w-0 flex-1 basis-64 flex-col">
      <span className="break-all font-semibold">{lastName(item.path)}</span>
      <span className="text-fg-muted tabular-nums">{details.join(" · ")}</span>
      {item.path.includes("/") && (
        <span className="break-all font-mono text-fg-subtle text-xs">
          {item.path.slice(0, item.path.lastIndexOf("/"))}
        </span>
      )}
    </div>
  );
}
