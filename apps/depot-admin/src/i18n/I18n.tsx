import { FluentBundle, FluentResource, type FluentVariable } from "@fluent/bundle";
import { createContext, type ReactNode, useContext, useMemo } from "react";
import englishSource from "./en.ftl?raw";
import frenchSource from "./fr.ftl?raw";

export type Locale = "en" | "fr";
export type Translate = (id: string, args?: Record<string, FluentVariable>) => string;

const SOURCES: Record<Locale, string> = { en: englishSource, fr: frenchSource };

function createBundle(locale: Locale): FluentBundle {
  const bundle = new FluentBundle(locale, { useIsolating: false });
  const errors = bundle.addResource(new FluentResource(SOURCES[locale]));
  for (const error of errors) console.error(`Fluent ${locale}:`, error);
  return bundle;
}

const BUNDLES: Record<Locale, FluentBundle> = { en: createBundle("en"), fr: createBundle("fr") };

/** The admin follows the browser language: French or English. */
function browserLocale(): Locale {
  const preferred = navigator.languages.find((tag) => tag.startsWith("fr") || tag.startsWith("en"));
  return preferred?.startsWith("fr") ? "fr" : "en";
}

function format(bundle: FluentBundle, id: string, args?: Record<string, FluentVariable>) {
  const message = bundle.getMessage(id);
  if (!message?.value) return null;
  return bundle.formatPattern(message.value, args);
}

type I18nValue = { locale: Locale; t: Translate };
const I18nContext = createContext<I18nValue | null>(null);

export function I18nProvider({ children }: { children: ReactNode }) {
  const value = useMemo<I18nValue>(() => {
    const locale = browserLocale();
    const t: Translate = (id, args) =>
      format(BUNDLES[locale], id, args) ?? format(BUNDLES.en, id, args) ?? id;
    return { locale, t };
  }, []);
  document.documentElement.lang = value.locale;
  return <I18nContext value={value}>{children}</I18nContext>;
}

export function useI18n(): I18nValue {
  const value = useContext(I18nContext);
  if (!value) throw new Error("useI18n is used outside I18nProvider.");
  return value;
}
