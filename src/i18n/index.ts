import i18n, { type BackendModule, type ResourceKey } from "i18next";
import { initReactI18next } from "react-i18next";
import {
  DEFAULT_LANGUAGE,
  syncDocumentLanguage,
  type Language,
} from "./languages";

const LOCALE_LOADERS: Record<
  Language,
  () => Promise<{ default: ResourceKey }>
> = {
  zh: () => import("./locales/zh.json"),
};

const inFlightLoads = new Map<Language, Promise<ResourceKey>>();

const loadLocaleResource = (language: Language): Promise<ResourceKey> => {
  const existing = inFlightLoads.get(language);
  if (existing) return existing;
  const promise = LOCALE_LOADERS[language]()
    .then((module) => module.default)
    .finally(() => {
      inFlightLoads.delete(language);
    });
  inFlightLoads.set(language, promise);
  return promise;
};

const hasPopulatedBundle = (language: Language): boolean => {
  if (!i18n.hasResourceBundle(language, "translation")) return false;
  const bundle = i18n.getResourceBundle(language, "translation") as
    | Record<string, unknown>
    | undefined;
  return Boolean(bundle && Object.keys(bundle).length > 0);
};

export const ensureLocaleLoaded = async (language: Language): Promise<void> => {
  if (hasPopulatedBundle(language)) return;
  const resource = await loadLocaleResource(language);
  i18n.addResourceBundle(language, "translation", resource, true, true);
};

const localeBackend: BackendModule = {
  type: "backend",
  init() {},
  read(language, _namespace, callback) {
    if (language !== DEFAULT_LANGUAGE) {
      callback(null, {});
      return;
    }
    loadLocaleResource(DEFAULT_LANGUAGE)
      .then((resource) => callback(null, resource))
      .catch((error) => callback(error as Error, null));
  },
};

syncDocumentLanguage(DEFAULT_LANGUAGE);
i18n.on("languageChanged", syncDocumentLanguage);

export const i18nReady: Promise<void> = i18n
  .use(localeBackend)
  .use(initReactI18next)
  .init({
    lng: DEFAULT_LANGUAGE,
    fallbackLng: DEFAULT_LANGUAGE,
    load: "currentOnly",
    partialBundledLanguages: true,

    interpolation: {
      escapeValue: false, // React 已经默认转义
    },

    react: {
      useSuspense: false,
    },

    // 开发模式下显示调试信息
    debug: false,
  })
  .then(async () => {
    await ensureLocaleLoaded(DEFAULT_LANGUAGE);
  });

/**
 * 界面已固定为简体中文 `zh`：确保中文资源已加载并同步本地语言标记。
 */
export const syncLanguageFromSettings = async (
  _language?: string | null,
): Promise<void> => {
  await i18nReady;
  await ensureLocaleLoaded(DEFAULT_LANGUAGE);
  if (i18n.language !== DEFAULT_LANGUAGE) {
    await i18n.changeLanguage(DEFAULT_LANGUAGE);
  }

  try {
    if (window.localStorage.getItem("language") !== DEFAULT_LANGUAGE) {
      window.localStorage.setItem("language", DEFAULT_LANGUAGE);
    }
  } catch (error) {
    console.warn("[i18n] Failed to persist language preference", error);
  }
};

export default i18n;
