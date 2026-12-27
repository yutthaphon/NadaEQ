import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';
import en from '../locales/en.json';
import th from '../locales/th.json';

type WidenStrings<T> = T extends string
  ? string
  : T extends object
    ? { [K in keyof T]: WidenStrings<T[K]> }
    : T;

type AssertExactSchema<A, B> = [WidenStrings<A>] extends [WidenStrings<B>]
  ? [WidenStrings<B>] extends [WidenStrings<A>]
    ? true
    : never
  : never;

// Compile-time check: every key tree in th.json must match en.json identically.
const _assertEnThParity: AssertExactSchema<typeof en, typeof th> = true;
void _assertEnThParity;

export const LOCALE_REGISTRY = {
  en,
  th,
} as const;

export type LocaleDict = WidenStrings<typeof en>;
export type LanguageCode = keyof typeof LOCALE_REGISTRY;
export type LanguagePreference = 'auto' | LanguageCode;

type DotKeys<T, Prefix extends string = ''> = {
  [K in keyof T & string]: T[K] extends string
    ? `${Prefix}${K}`
    : DotKeys<T[K], `${Prefix}${K}.`>;
}[keyof T & string];

export type TranslationKey = DotKeys<typeof en>;
export type TranslationParams = Record<string, string | number>;
export type TranslateFn = (key: TranslationKey, params?: TranslationParams) => string;

export interface LocaleInfo {
  code: LanguageCode;
  name: string;
  nativeName: string;
  shortLabel: string;
}

export const AVAILABLE_LOCALES: LocaleInfo[] = (
  Object.keys(LOCALE_REGISTRY) as LanguageCode[]
).map((code) => ({
  code,
  name: LOCALE_REGISTRY[code]._meta.name,
  nativeName: LOCALE_REGISTRY[code]._meta.nativeName,
  shortLabel: LOCALE_REGISTRY[code]._meta.shortLabel,
}));

const STORAGE_KEY = 'nadaeq_ui_lang';

function isLanguageCode(value: string): value is LanguageCode {
  return value in LOCALE_REGISTRY;
}

export function normalizeLanguagePreference(raw?: string | null): LanguagePreference {
  if (!raw) return 'auto';
  const norm = raw.trim().toLowerCase();
  if (norm === 'auto' || norm === '') return 'auto';
  if (isLanguageCode(norm)) return norm;
  const base = norm.split('-')[0];
  if (isLanguageCode(base)) return base;
  return 'auto';
}

export function detectSystemLanguage(): LanguageCode {
  if (typeof navigator === 'undefined') return 'en';
  const candidates =
    Array.isArray(navigator.languages) && navigator.languages.length > 0
      ? navigator.languages
      : [navigator.language];
  for (const cand of candidates) {
    const base = (cand || '').toLowerCase().split('-')[0];
    if (isLanguageCode(base)) {
      return base;
    }
  }
  return 'en';
}

export function resolveLanguageCode(pref: LanguagePreference): LanguageCode {
  return pref === 'auto' ? detectSystemLanguage() : pref;
}

function readCachedPreference(): LanguagePreference {
  try {
    return normalizeLanguagePreference(window.localStorage.getItem(STORAGE_KEY));
  } catch {
    return 'auto';
  }
}

function writeCachedPreference(pref: LanguagePreference): void {
  try {
    window.localStorage.setItem(STORAGE_KEY, pref);
  } catch {
    // Ignore storage quota/privacy restrictions
  }
}

function lookupPath(dict: Record<string, unknown>, key: string): string | null {
  const parts = key.split('.');
  let cur: unknown = dict;
  for (const part of parts) {
    if (cur && typeof cur === 'object' && part in cur) {
      cur = (cur as Record<string, unknown>)[part];
    } else {
      return null;
    }
  }
  return typeof cur === 'string' ? cur : null;
}

function interpolate(template: string, params?: TranslationParams): string {
  if (!params) return template;
  return template.replace(/\{\{(\w+)\}\}/g, (match, name: string) => {
    if (name in params) {
      return String(params[name]);
    }
    return match;
  });
}

export function translate(
  locale: LanguageCode,
  key: TranslationKey,
  params?: TranslationParams,
): string {
  const activeDict = LOCALE_REGISTRY[locale] as unknown as Record<string, unknown>;
  const fallbackDict = LOCALE_REGISTRY.en as unknown as Record<string, unknown>;
  const raw = lookupPath(activeDict, key) ?? lookupPath(fallbackDict, key) ?? key;
  return interpolate(raw, params);
}

interface I18nContextValue {
  locale: LanguageCode;
  preference: LanguagePreference;
  availableLocales: LocaleInfo[];
  t: TranslateFn;
  syncFromConfig: (raw?: string | null) => void;
}

const I18nContext = createContext<I18nContextValue>({
  locale: 'en',
  preference: 'auto',
  availableLocales: AVAILABLE_LOCALES,
  t: (key, params) => translate('en', key, params),
  syncFromConfig: () => {},
});

export const I18nProvider: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const [preference, setPreference] = useState<LanguagePreference>(() => readCachedPreference());

  const locale = useMemo(() => resolveLanguageCode(preference), [preference]);

  const syncFromConfig = useCallback((raw?: string | null) => {
    const next = normalizeLanguagePreference(raw);
    writeCachedPreference(next);
    setPreference((cur) => (cur === next ? cur : next));
  }, []);

  const t = useCallback<TranslateFn>(
    (key, params) => translate(locale, key, params),
    [locale],
  );

  useEffect(() => {
    document.documentElement.lang = locale;
    document.title = translate(locale, 'meta.windowTitle');
  }, [locale]);

  const value = useMemo<I18nContextValue>(
    () => ({
      locale,
      preference,
      availableLocales: AVAILABLE_LOCALES,
      t,
      syncFromConfig,
    }),
    [locale, preference, t, syncFromConfig],
  );

  return <I18nContext.Provider value={value}>{children}</I18nContext.Provider>;
};

export function useI18n(): I18nContextValue {
  return useContext(I18nContext);
}
