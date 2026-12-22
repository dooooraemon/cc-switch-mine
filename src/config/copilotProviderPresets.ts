import type { PresetTheme } from "./claudeProviderPresets";
import type { PresetFamilyFields } from "./presetFamilies";
import type { ProviderCategory } from "@/types";
import {
  type CopilotByokConfig,
  normalizeCopilotProviderId,
} from "./copilotConfig";

export * from "./copilotConfig";

export interface CopilotOfficialSettingsConfig {
  env: Record<string, string>;
  reasoningEffort?: string;
}

export interface CopilotProviderPreset extends PresetFamilyFields {
  name: string;
  nameKey?: string;
  providerKey: string;
  websiteUrl: string;
  apiKeyUrl?: string;
  category?: ProviderCategory;
  isPartner?: boolean;
  partnerPromotionKey?: string;
  endpointCandidates?: string[];
  theme?: PresetTheme;
  icon?: string;
  iconColor?: string;
  /** 官方卡是 `{ env }`；自带模型卡是 `{ provider, models }`，`providerKey` 是默认卡片 id */
  settingsConfig: CopilotOfficialSettingsConfig | CopilotByokConfig;
  /** 官方卡模型输入框的下拉候选 */
  models?: string[];
}

export type CopilotByokPreset = Omit<
  CopilotProviderPreset,
  "settingsConfig"
> & { settingsConfig: CopilotByokConfig };

export const COPILOT_OFFICIAL_PRESET_ID = "copilot-official";

/** 用 Copilot CLI 自己的 GitHub 登录；模型可留空（用 Copilot 的默认 / `/model` 选择）。 */
export const copilotOfficialPreset: CopilotProviderPreset = {
  name: "GitHub Copilot",
  providerKey: COPILOT_OFFICIAL_PRESET_ID,
  websiteUrl: "https://github.com/features/copilot/cli",
  icon: "githubcopilot",
  iconColor: "currentColor",
  category: "official",
  settingsConfig: { env: {} },
  models: [
    "auto",
    "claude-sonnet-5.5",
    "claude-opus-5.6",
    "claude-opus-5.5",
    "claude-haiku-5.5",
    "gpt-6-sol",
    "gpt-6-luna",
    "gpt-5.6-terra",
  ],
};

/** 预设的默认卡片 id：去掉 `cc-switch-` 前缀。 */
export function copilotPresetProviderId(providerKey: string): string {
  return normalizeCopilotProviderId(providerKey.replace(/^cc-switch-/, ""));
}

export const copilotProviderPresets: CopilotByokPreset[] = [];
