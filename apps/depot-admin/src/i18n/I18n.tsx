import { createBundles, I18nProvider as SharedProvider } from "@patina/ui";
import type { ReactNode } from "react";
import englishSource from "./en.ftl?raw";
import frenchSource from "./fr.ftl?raw";

export type { Locale, Translate } from "@patina/ui";
export { useI18n } from "@patina/ui";

const BUNDLES = createBundles({ en: englishSource, fr: frenchSource });

/** The admin follows the browser language: French or English. */
export function I18nProvider({ children }: { children: ReactNode }) {
  return (
    <SharedProvider bundles={BUNDLES} language="system">
      {children}
    </SharedProvider>
  );
}
