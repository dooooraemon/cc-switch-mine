/**
 * 预设的「厂商 / 版本」：同一家的国内站、海外站、各种套餐在添加供应商第 1 步合成一行，
 * 第 2 步的预设条里再选版本。只是显示用的分组，不影响请求和 `category`。
 */
export interface PresetFamilyInfo {
  /** 合成那一行的名称 */
  name: string;
  /** 名称需要翻译时用的 i18n key */
  nameKey?: string;
  /** 套餐的显示顺序 */
  planOrder?: readonly PresetPlanKey[];
}

export const PRESET_FAMILIES: Record<string, PresetFamilyInfo> = {};

export type PresetFamilyId = string;

export const PRESET_PLAN_KEYS = [
  "payg",
  "coding",
  "codingPlan",
  "agentPlan",
  "tokenPlan",
  "enterpriseLite",
  "enterprisePro",
  "stepPlan",
  "aksk",
  "apiKey",
] as const;

export type PresetPlanKey = (typeof PRESET_PLAN_KEYS)[number];

export const PRESET_REGION_KEYS = ["cn", "intl"] as const;

export type PresetRegionKey = (typeof PRESET_REGION_KEYS)[number];

/** 各应用预设接口共用的字段 */
export interface PresetFamilyFields {
  /** 厂商（同一家的多个版本合成一行），见 PRESET_FAMILIES */
  family?: PresetFamilyId;
  /** 套餐，见 PRESET_PLAN_KEYS */
  planKey?: PresetPlanKey;
  /** 地区，见 PRESET_REGION_KEYS */
  regionKey?: PresetRegionKey;
}
