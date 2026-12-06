/**
 * 界面语言的唯一来源（已精简为仅简体中文 `zh`）。
 * 后端（settings.rs 的 LANGUAGES、tray.rs 的 map_locale_to_tray_language）
 * 和这里由 tests/config/languages.test.ts 比对 tests/config/languages.json。
 */
export const LANGUAGES = [
  { id: "zh", labelKey: "settings.languageOptionChinese", locale: "zh-CN" },
] as const;

export type Language = (typeof LANGUAGES)[number]["id"];

export const DEFAULT_LANGUAGE: Language = "zh";

/** 界面已固定为简体中文，任何区域均返回 `zh`。 */
export function languageFromLocale(_locale: string): Language {
  return DEFAULT_LANGUAGE;
}

/**
 * 把页面 `<html lang>` 设为简体中文 BCP 47 标签 `zh-CN`。
 */
export function syncDocumentLanguage(_language?: unknown): void {
  if (typeof document === "undefined") return;
  document.documentElement.lang = "zh-CN";
}
