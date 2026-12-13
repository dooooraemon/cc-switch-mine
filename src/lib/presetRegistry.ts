import {
  useCallback,
  useContext,
  useEffect,
  useRef,
  useState,
  useSyncExternalStore,
} from "react";
import {
  QueryClientContext,
  useQuery,
  useQueryClient,
} from "@tanstack/react-query";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { useTauriEvent } from "@/hooks/useTauriEvent";
import {
  PRESETS_UPDATED_EVENT,
  presetSyncApi,
  type AppPresetPatch,
  type PresetRefreshResult,
  type PresetSyncSource,
  type RemotePresetManifest,
  type RemotePresetsPayload,
} from "@/lib/api/preset-sync";
import {
  providerPresets,
  type ProviderPreset,
} from "@/config/claudeProviderPresets";
import {
  codexProviderPresets,
  type CodexProviderPreset,
} from "@/config/codexProviderPresets";
import {
  claudeDesktopProviderPresets,
  type ClaudeDesktopProviderPreset,
} from "@/config/claudeDesktopProviderPresets";
import {
  geminiProviderPresets,
  type GeminiProviderPreset,
} from "@/config/geminiProviderPresets";
import { PRESET_SEARCH_ALIASES } from "@/config/presetSearchAliases";
import { PRESET_SORT_WEIGHTS } from "@/config/presetSortOrder";

/** 与安装包一同编译的内置预设基线版本号（须与后端常量保持一致）。 */
export const BUILTIN_PRESET_MANIFEST_VERSION = "2026.12.13.1";
/** 当前客户端支持的清单 Schema 版本。 */
export const SUPPORTED_PRESET_SCHEMA_VERSION = 1;
export const REMOTE_PRESETS_QUERY_KEY = ["remote-presets"] as const;

export type PresetIdPrefix = "claude" | "codex" | "claude-desktop" | "gemini";

/**
 * 合并单个应用的增量补丁：同名原位覆写、`hide` 标记隐藏但不删元素、新增追加末尾。
 * 没有任何覆盖时直接返回内置数组引用，保证引用稳定。
 */
export function mergeAppPresets<T extends { name: string; hidden?: boolean }>(
  builtin: readonly T[],
  patch?: AppPresetPatch<T>,
): readonly T[] {
  const upsert = Array.isArray(patch?.upsert) ? patch.upsert : [];
  const hide = Array.isArray(patch?.hide) ? patch.hide : [];
  if (upsert.length === 0 && hide.length === 0) {
    return builtin;
  }

  const merged = builtin.map((preset) => structuredClone(preset));
  const indexByName = new Map<string, number>();
  merged.forEach((preset, index) => {
    if (!indexByName.has(preset.name)) {
      indexByName.set(preset.name, index);
    }
  });

  for (const name of hide) {
    const index = indexByName.get(name);
    if (index !== undefined) {
      merged[index] = { ...merged[index], hidden: true };
    }
  }

  for (const preset of upsert) {
    const item = structuredClone(preset);
    const index = indexByName.get(item.name);
    if (index !== undefined) {
      merged[index] = item;
    } else {
      indexByName.set(item.name, merged.length);
      merged.push(item);
    }
  }

  return merged;
}

function mergeRecord<V>(
  builtin: Record<string, V>,
  patch?: Record<string, V>,
): Record<string, V> {
  if (!patch || Object.keys(patch).length === 0) {
    return builtin;
  }
  return { ...builtin, ...patch };
}

export function mergeSearchAliases(
  builtin: Record<string, string>,
  patch?: Record<string, string>,
): Record<string, string> {
  return mergeRecord(builtin, patch);
}

export function mergeSortWeights(
  builtin: Record<string, number>,
  patch?: Record<string, number>,
): Record<string, number> {
  return mergeRecord(builtin, patch);
}

/**
 * 按预设 ID 回查预设：优先匹配稳定名称键（`<prefix>:<name>`），
 * 再回退旧下标格式（`<prefix>-<index>`）。
 */
export function resolvePresetById<T extends { name: string }>(
  prefix: PresetIdPrefix,
  presets: readonly T[],
  presetId: string | null | undefined,
): T | undefined {
  if (!presetId) return undefined;
  const stablePrefix = `${prefix}:`;
  if (presetId.startsWith(stablePrefix)) {
    const name = presetId.slice(stablePrefix.length);
    return presets.find((preset) => preset.name === name);
  }
  const legacyPrefix = `${prefix}-`;
  if (presetId.startsWith(legacyPrefix)) {
    const indexText = presetId.slice(legacyPrefix.length);
    if (/^\d+$/.test(indexText)) {
      return presets[Number(indexText)];
    }
  }
  return undefined;
}

export interface EffectivePresetMeta {
  effectiveVersion: string;
  builtinVersion: string;
  source: PresetSyncSource;
  sourceUrl: string;
  fetchedAt: number | null;
  lastCheckedAt: number | null;
  notes: string | null;
  /** 当前是否有远端增量清单生效。 */
  manifestActive: boolean;
}

export interface EffectivePresetSnapshot {
  manifest: RemotePresetManifest | null;
  claude: readonly ProviderPreset[];
  codex: readonly CodexProviderPreset[];
  claudeDesktop: readonly ClaudeDesktopProviderPreset[];
  gemini: readonly GeminiProviderPreset[];
  searchAliases: Record<string, string>;
  sortWeights: Record<string, number>;
  remoteCommonProbeModels: Record<string, string[]>;
  meta: EffectivePresetMeta;
}

const EMPTY_REMOTE_COMMON_PROBE_MODELS: Record<string, string[]> = {};

function buildEffectivePresetSnapshot(
  payload: RemotePresetsPayload | null,
): EffectivePresetSnapshot {
  const manifest = payload?.manifest ?? null;
  const remoteCommonProbeModels = manifest?.commonProbeModels;
  return {
    manifest,
    claude: mergeAppPresets(providerPresets, manifest?.claude),
    codex: mergeAppPresets(codexProviderPresets, manifest?.codex),
    claudeDesktop: mergeAppPresets(
      claudeDesktopProviderPresets,
      manifest?.claudeDesktop,
    ),
    gemini: mergeAppPresets(geminiProviderPresets, manifest?.gemini),
    searchAliases: mergeSearchAliases(
      PRESET_SEARCH_ALIASES,
      manifest?.searchAliases,
    ),
    sortWeights: mergeSortWeights(PRESET_SORT_WEIGHTS, manifest?.sortWeights),
    remoteCommonProbeModels:
      remoteCommonProbeModels && Object.keys(remoteCommonProbeModels).length > 0
        ? { ...remoteCommonProbeModels }
        : EMPTY_REMOTE_COMMON_PROBE_MODELS,
    meta: {
      effectiveVersion:
        payload?.effectiveVersion ?? BUILTIN_PRESET_MANIFEST_VERSION,
      builtinVersion:
        payload?.builtinVersion ?? BUILTIN_PRESET_MANIFEST_VERSION,
      source: payload?.source ?? "builtin",
      sourceUrl: payload?.sourceUrl ?? "",
      fetchedAt: payload?.fetchedAt ?? null,
      lastCheckedAt: payload?.lastCheckedAt ?? null,
      notes: payload?.notes ?? null,
      manifestActive: manifest !== null,
    },
  };
}

let currentPayload: RemotePresetsPayload | null = null;
let currentSnapshot = buildEffectivePresetSnapshot(null);
const listeners = new Set<() => void>();

export function subscribePresetRegistry(listener: () => void): () => void {
  listeners.add(listener);
  return () => {
    listeners.delete(listener);
  };
}

export function getEffectivePresetSnapshot(): EffectivePresetSnapshot {
  return currentSnapshot;
}

/** 写入当前有效载荷；同一引用直接跳过，避免无意义重渲染。 */
export function setRemotePresetsPayload(
  payload: RemotePresetsPayload | null,
): void {
  if (currentPayload === payload) return;
  currentPayload = payload;
  currentSnapshot = buildEffectivePresetSnapshot(payload);
  for (const listener of [...listeners]) {
    listener();
  }
}

/** 供测试清理：恢复为内置基线。 */
export function resetRemotePresetsStore(): void {
  setRemotePresetsPayload(null);
}

export function getEffectiveClaudePresets(): readonly ProviderPreset[] {
  return currentSnapshot.claude;
}

export function getEffectiveCodexPresets(): readonly CodexProviderPreset[] {
  return currentSnapshot.codex;
}

export function getEffectiveClaudeDesktopPresets(): readonly ClaudeDesktopProviderPreset[] {
  return currentSnapshot.claudeDesktop;
}

export function getEffectiveGeminiPresets(): readonly GeminiProviderPreset[] {
  return currentSnapshot.gemini;
}

export function getEffectiveSearchAliases(): Record<string, string> {
  return currentSnapshot.searchAliases;
}

export function getEffectiveSortWeights(): Record<string, number> {
  return currentSnapshot.sortWeights;
}

export function getEffectiveRemoteCommonProbeModels(): Record<
  string,
  string[]
> {
  return currentSnapshot.remoteCommonProbeModels;
}

export function getEffectivePresetMeta(): EffectivePresetMeta {
  return currentSnapshot.meta;
}

function useEffectiveSnapshot(): EffectivePresetSnapshot {
  return useSyncExternalStore(
    subscribePresetRegistry,
    getEffectivePresetSnapshot,
    getEffectivePresetSnapshot,
  );
}

export function useEffectiveClaudePresets(): readonly ProviderPreset[] {
  return useEffectiveSnapshot().claude;
}

export function useEffectiveCodexPresets(): readonly CodexProviderPreset[] {
  return useEffectiveSnapshot().codex;
}

export function useEffectiveClaudeDesktopPresets(): readonly ClaudeDesktopProviderPreset[] {
  return useEffectiveSnapshot().claudeDesktop;
}

export function useEffectiveGeminiPresets(): readonly GeminiProviderPreset[] {
  return useEffectiveSnapshot().gemini;
}

export function useEffectiveSearchAliases(): Record<string, string> {
  return useEffectiveSnapshot().searchAliases;
}

export function useEffectiveSortWeights(): Record<string, number> {
  return useEffectiveSnapshot().sortWeights;
}

export function useEffectiveRemoteCommonProbeModels(): Record<
  string,
  string[]
> {
  return useEffectiveSnapshot().remoteCommonProbeModels;
}

export function useEffectivePresetMeta(): EffectivePresetMeta {
  return useEffectiveSnapshot().meta;
}

/**
 * 应用启动时挂载一次：先拉取本地已校验缓存（失败静默降级内置基线），
 * 再监听后端热更新事件并同步 Query 缓存。
 */
export function useRemotePresetsBootstrap(): void {
  const queryClient = useQueryClient();
  const { data } = useQuery({
    queryKey: REMOTE_PRESETS_QUERY_KEY,
    queryFn: () => presetSyncApi.getCachedRemotePresets(),
    retry: false,
    staleTime: Infinity,
  });

  useEffect(() => {
    if (data) {
      setRemotePresetsPayload(data);
    }
  }, [data]);

  useTauriEvent<RemotePresetsPayload>(PRESETS_UPDATED_EVENT, (payload) => {
    setRemotePresetsPayload(payload);
    queryClient.setQueryData(REMOTE_PRESETS_QUERY_KEY, payload);
  });
}

export interface RefreshRemotePresetsResult {
  refresh: () => Promise<PresetRefreshResult | null>;
  isRefreshing: boolean;
}

/**
 * 手动「刷新预设」：拉取远端清单，成功时写入 store 与 Query 缓存并提示结果，
 * 失败时提示原因但不打断用户正在编辑的草稿。
 */
export function useRefreshRemotePresets(): RefreshRemotePresetsResult {
  const { t } = useTranslation();
  const queryClient = useContext(QueryClientContext);
  const [isRefreshing, setIsRefreshing] = useState(false);
  const mountedRef = useRef(true);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
    };
  }, []);

  const refresh = useCallback(async (): Promise<PresetRefreshResult | null> => {
    if (mountedRef.current) {
      setIsRefreshing(true);
    }
    try {
      const result = await presetSyncApi.refreshRemotePresets();
      setRemotePresetsPayload(result.payload);
      queryClient?.setQueryData(REMOTE_PRESETS_QUERY_KEY, result.payload);
      const version = result.payload.effectiveVersion;
      toast.success(
        result.updated
          ? t("presetSync.updated", { version })
          : t("presetSync.upToDate", { version }),
      );
      return result;
    } catch (error) {
      toast.error(t("presetSync.refreshFailed"), {
        description: extractErrorMessage(error) || undefined,
      });
      return null;
    } finally {
      if (mountedRef.current) {
        setIsRefreshing(false);
      }
    }
  }, [queryClient, t]);

  return { refresh, isRefreshing };
}
