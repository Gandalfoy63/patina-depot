import type { Locale } from "../i18n/I18n";

const BYTE_UNITS: Record<Locale, readonly string[]> = {
  en: ["B", "KB", "MB", "GB", "TB"],
  // French counts in octets.
  fr: ["o", "ko", "Mo", "Go", "To"],
};
const BYTES_PER_UNIT = 1000;

export function formatBytes(bytes: number, locale: Locale): string {
  let value = bytes;
  let unit = 0;
  const units = BYTE_UNITS[locale];
  while (value >= BYTES_PER_UNIT && unit < units.length - 1) {
    value /= BYTES_PER_UNIT;
    unit += 1;
  }
  const digits = unit === 0 || value >= 100 ? 0 : 1;
  return `${value.toLocaleString(locale, { maximumFractionDigits: digits })} ${units[unit]}`;
}

/** Depot timestamps are Unix seconds. */
export function formatDate(seconds: number, locale: Locale): string {
  return new Date(seconds * 1000).toLocaleString(locale, {
    dateStyle: "medium",
    timeStyle: "short",
  });
}
