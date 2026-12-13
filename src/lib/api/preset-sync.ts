import { invoke } from "@tauri-apps/api/core";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { ClaudeDesktopProviderPreset } from "@/config/claudeDesktopProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";

/** 后端有效预设清单变化时推送的事件名。 */
export const PRESETS_UPDATED_EVENT = "presets-updated";

/** 单个应用的增量补丁：`upsert` 同名原位替换/新增追加，`hide` 只标记隐藏。 */
export interface AppPresetPatch<T> {
  upsert?: T[];
  hide?: string[];
}

/** `presets/manifest.json` v1 的前端类型镜像（字段与后端校验保持一致）。 */
export interface RemotePresetManifest {
  schemaVersion: number;
  manifestVersion: string;
  minAppVersion?: string;
  updatedAt?: string;
  notes?: string;
  claude?: AppPresetPatch<ProviderPreset>;
  codex?: AppPresetPatch<CodexProviderPreset>;
  claudeDesktop?: AppPresetPatch<ClaudeDesktopProviderPreset>;
  gemini?: AppPresetPatch<GeminiProviderPreset>;
  searchAliases?: Record<string, string>;
  sortWeights?: Record<string, number>;
  commonProbeModels?: Record<string, string[]>;
}

export type PresetSyncSource = "remote" | "builtin";

/** 前端读取缓存与热更新事件共用的有效预设载荷。 */
export interface RemotePresetsPayload {
  manifest: RemotePresetManifest | null;
  effectiveVersion: string;
  builtinVersion: string;
  source: PresetSyncSource;
  sourceUrl: string;
  fetchedAt: number | null;
  lastCheckedAt: number | null;
  notes: string | null;
}

/** 手动刷新结果。 */
export interface PresetRefreshResult {
  /** 有效清单内容或来源发生变化（含远端升级与远端回退至内置基线）。 */
  updated: boolean;
  /** 命中 HTTP 304。 */
  notModified: boolean;
  payload: RemotePresetsPayload;
}

/** 设置页展示的同步状态。 */
export interface PresetSyncStatus {
  enabled: boolean;
  effectiveVersion: string;
  builtinVersion: string;
  source: PresetSyncSource;
  sourceUrl: string;
  fetchedAt: number | null;
  lastCheckedAt: number | null;
  notes: string | null;
  lastError: string | null;
}

export const presetSyncApi = {
  async getCachedRemotePresets(): Promise<RemotePresetsPayload> {
    return await invoke("get_cached_remote_presets");
  },

  async refreshRemotePresets(): Promise<PresetRefreshResult> {
    return await invoke("refresh_remote_presets");
  },

  async getPresetSyncStatus(): Promise<PresetSyncStatus> {
    return await invoke("get_preset_sync_status");
  },
};
