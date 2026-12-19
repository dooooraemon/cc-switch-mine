import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { useSettingsQuery } from "@/lib/query";
import { DEFAULT_LANGUAGE, type Language } from "@/i18n/languages";
import type { Settings } from "@/types";
import { sanitizeDirectoryFields } from "@/config/directoryApps";

export type SettingsFormState = Omit<Settings, "language"> & {
  language: Language;
};

const normalizeLanguage = (_lang?: string | null): Language => DEFAULT_LANGUAGE;

export function normalizeSettings(data: Settings): SettingsFormState {
  return {
    ...data,
    showInTray: data.showInTray ?? true,
    minimizeToTrayOnClose: data.minimizeToTrayOnClose ?? true,
    useAppWindowControls: data.useAppWindowControls ?? false,
    enableClaudePluginIntegration: data.enableClaudePluginIntegration ?? false,
    silentStartup: data.silentStartup ?? false,
    skipClaudeOnboarding: data.skipClaudeOnboarding ?? false,
    preserveCodexOfficialAuthOnSwitch:
      data.preserveCodexOfficialAuthOnSwitch ?? false,
    unifyCodexSessionHistory: data.unifyCodexSessionHistory ?? false,
    codexStackClassicTools: data.codexStackClassicTools ?? true,
    ...sanitizeDirectoryFields(data),
    language: DEFAULT_LANGUAGE,
  };
}

export interface UseSettingsFormResult {
  settings: SettingsFormState | null;
  isLoading: boolean;
  initialLanguage: Language;
  updateSettings: (updates: Partial<SettingsFormState>) => void;
  resetSettings: (serverData: Settings | null) => void;
  readPersistedLanguage: () => Language;
  syncLanguage: (lang: Language) => void;
}

/**
 * useSettingsForm - 表单状态管理
 */
export function useSettingsForm(): UseSettingsFormResult {
  const { i18n } = useTranslation();
  const { data, isLoading } = useSettingsQuery();

  const readPersistedLanguage = useCallback(
    (): Language => DEFAULT_LANGUAGE,
    [],
  );

  const savedSettings = useMemo(
    () => (data ? normalizeSettings(data) : null),
    [data],
  );
  const [settingsState, setSettingsState] = useState(savedSettings);
  const initialLanguageRef = useRef<Language>(DEFAULT_LANGUAGE);

  const syncLanguage = useCallback(
    (_lang: Language) => {
      if (i18n.language !== DEFAULT_LANGUAGE) {
        void i18n.changeLanguage(DEFAULT_LANGUAGE);
      }
    },
    [i18n],
  );

  // 后续查询返回新设置时同步表单。
  useEffect(() => {
    if (!savedSettings) return;
    setSettingsState(savedSettings);
    initialLanguageRef.current = DEFAULT_LANGUAGE;
    syncLanguage(DEFAULT_LANGUAGE);
  }, [savedSettings, syncLanguage]);

  const updateSettings = useCallback(
    (updates: Partial<SettingsFormState>) => {
      setSettingsState((prev) => {
        const base =
          prev ??
          ({
            showInTray: true,
            minimizeToTrayOnClose: true,
            useAppWindowControls: false,
            enableClaudePluginIntegration: false,
            skipClaudeOnboarding: false,
            preserveCodexOfficialAuthOnSwitch: false,
            unifyCodexSessionHistory: false,
            codexStackClassicTools: true,
            language: DEFAULT_LANGUAGE,
          } as SettingsFormState);

        const next: SettingsFormState = {
          ...base,
          ...updates,
          language: normalizeLanguage(updates.language),
        };

        if (updates.language) {
          syncLanguage(DEFAULT_LANGUAGE);
        }

        return next;
      });
    },
    [syncLanguage],
  );

  const resetSettings = useCallback(
    (serverData: Settings | null) => {
      if (!serverData) return;

      setSettingsState(normalizeSettings(serverData));
      syncLanguage(DEFAULT_LANGUAGE);
    },
    [syncLanguage],
  );

  return {
    settings: settingsState,
    isLoading,
    initialLanguage: initialLanguageRef.current,
    updateSettings,
    resetSettings,
    readPersistedLanguage,
    syncLanguage,
  };
}
