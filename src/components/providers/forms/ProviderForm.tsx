import {
  useEffect,
  useMemo,
  useState,
  useCallback,
  useRef,
  type ComponentProps,
} from "react";
import { useForm, useWatch, type Control } from "react-hook-form";
import { zodResolver } from "@hookform/resolvers/zod";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { Button } from "@/components/ui/button";
import { Form, FormField, FormItem, FormMessage } from "@/components/ui/form";
import { providerSchema, type ProviderFormData } from "@/lib/schemas/provider";
import {
  buildLocalProxyRequestOverrides,
  formatRequestOverrideObject,
} from "@/lib/requestOverrides";
import type { AppId, AuthCenterTarget } from "@/lib/api";
import {
  overlayClaudeProviderFields,
  withClaudeGatewayDefaults,
} from "@/utils/claudeEditorOverlay";
import { AgyConfigEditor } from "./AgyConfigEditor";
import {
  AGY_LIVE_CONFIG_KEY,
  agyLiveConfigText,
  parseAgyLiveConfig,
  useAgyLiveConfig,
} from "./hooks/useAgyLiveConfig";
import type {
  ProviderCategory,
  ProviderMeta,
  ClaudeApiFormat,
  ClaudeStackModel,
  CodexApiFormat,
  CodexCopilotApiFormat,
  CodexCatalogModel,
  CodexChatReasoning,
  PromptCacheRoutingMode,
  ClaudeApiKeyField,
} from "@/types";
import type { ProviderPreset } from "@/config/claudeProviderPresets";
import type { CodexProviderPreset } from "@/config/codexProviderPresets";
import type { GeminiProviderPreset } from "@/config/geminiProviderPresets";
import {
  useEffectiveClaudePresets,
  useEffectiveCodexPresets,
  useEffectiveGeminiPresets,
} from "@/lib/presetRegistry";
import { usesGeminiStyleForm } from "@/config/appConfig";
import type { UniversalProviderPreset } from "@/config/universalProviderPresets";
import {
  applyTemplateValues,
  getApiKeyFromConfig,
  hasApiKeyField,
} from "@/utils/providerConfigUtils";
import { mergeProviderMeta } from "@/utils/providerMetaUtils";
import { isValidBillingMultiplier } from "./BillingMultiplierField";
import {
  codexApiFormatFromWireApi,
  extractCodexWireApi,
  setCodexWireApi,
  extractCodexModelName,
  setCodexModelName as setCodexModelNameInConfig,
} from "@/utils/codexConfigUtils";
import { getCodexCustomTemplate } from "@/config/codexTemplates";
import CodexConfigEditor from "./CodexConfigEditor";
import { CommonConfigEditor } from "./CommonConfigEditor";
import {
  ProviderPresetSelector,
  type PresetEntry as SelectorPresetEntry,
} from "./ProviderPresetSelector";
import { ApplyPresetToEditDialog } from "./ApplyPresetToEditDialog";
import {
  mergeClaudePresetDraft,
  mergeCodexPresetDraft,
  mergeGeminiPresetDraft,
  type PresetApplyFields,
} from "./helpers/applyPresetToDraft";
import { BasicFormFields } from "./BasicFormFields";
import { ClaudeFormFields } from "./ClaudeFormFields";
import {
  toClaudeReasoningEffortChoice,
  type ClaudeReasoningEffortChoice,
} from "./ClaudeReasoningEffortField";
import {
  toUpstreamStreamModeChoice,
  upstreamStreamModeMeta,
  type UpstreamStreamModeChoice,
} from "./UpstreamStreamModeField";
import type { DirectModeFormatNotice } from "./shared";
import {
  claudeModelsFromConfig,
  createClaudeStackModelRow,
  normalizeClaudeStackModels,
  type ClaudeStackModelRow,
} from "./ClaudeStackModelsField";
import { setClaudeOneMMarker } from "./hooks/useModelState";
import { useAppMode } from "@/lib/query/proxy";
import { ClaudeDesktopProviderForm } from "./ClaudeDesktopProviderForm";
import { CodexFormFields } from "./CodexFormFields";
import { GeminiFormFields } from "./GeminiFormFields";
import { CopilotProviderForm } from "./CopilotProviderForm";
import { AgyAccountSelect } from "./AgyOAuthSection";
import {
  AGY_MODEL_ISSUE_KEYS,
  AgyGatewayFields,
  agyGatewayFromSettings,
  agyGatewayIssue,
  agyGatewayToSettings,
  mergeAgyModelsFromLiveConfig,
  type AgyGatewayDraft,
  type AgyModelRow,
} from "./AgyGatewayFields";
import { ClaudeAccountSelect } from "./ClaudeOfficialSection";
import type { AppMode } from "@/types/proxy";
import {
  useProviderCategory,
  useDraftEditorProjection,
  type EditorBaseChange,
  useApiKeyState,
  useBaseUrlState,
  useModelState,
  useCodexConfigState,
  useApiKeyLink,
  useTemplateValues,
  useSpeedTestEndpoints,
  useCodexTomlValidation,
  useGeminiConfigState,
  useCopilotAuth,
  useCodexOauth,
} from "./hooks";
import { ConfirmDialog } from "@/components/ConfirmDialog";
import {
  CLAUDE_DEFAULT_CONFIG,
  CODEX_DEFAULT_CONFIG,
  GEMINI_DEFAULT_CONFIG,
} from "./helpers/defaultConfigs";
import {
  canSwitchAgyAccount,
  resolveManagedAccountId,
} from "@/lib/authBinding";
import { resolveCodexOfficialIdentity } from "@/utils/providerCapabilities";
import { normalizeEnabledCodexChatEffortParam } from "./helpers/codexChatReasoning";
import { appHas } from "@/config/appSpecs";

type PresetEntry = {
  id: string;
  preset: ProviderPreset | CodexProviderPreset | GeminiProviderPreset;
};

function getPresetProviderType(
  preset: PresetEntry["preset"] | null | undefined,
): "github_copilot" | "codex_oauth" | undefined {
  if (!preset || !("providerType" in preset)) return undefined;
  return preset.providerType === "github_copilot" ||
    preset.providerType === "codex_oauth"
    ? preset.providerType
    : undefined;
}

export const normalizeCodexCatalogModelsForSave = (
  models: CodexCatalogModel[],
): CodexCatalogModel[] => {
  const seen = new Set<string>();
  const normalized: CodexCatalogModel[] = [];

  for (const item of models) {
    const model = item.model.trim();
    if (!model || seen.has(model)) continue;
    seen.add(model);

    const displayName = item.displayName?.trim();
    const rawContextWindow = String(item.contextWindow ?? "").replace(
      /[^\d]/g,
      "",
    );
    const contextWindow = rawContextWindow
      ? Number.parseInt(rawContextWindow, 10)
      : undefined;

    const inputModalities = item.inputModalities?.filter(
      (m) => typeof m === "string" && m.trim(),
    );

    const baseInstructions = item.baseInstructions?.trim();
    const reasoningLevels = item.reasoningLevels
      ?.filter((level) => typeof level === "string" && level.trim())
      .map((level) => level.trim());
    const defaultReasoningLevel = item.defaultReasoningLevel?.trim();

    normalized.push({
      model,
      ...(displayName ? { displayName } : {}),
      ...(contextWindow && contextWindow > 0 ? { contextWindow } : {}),
      ...(typeof item.fast === "boolean" ? { fast: item.fast } : {}),
      ...(typeof item.lite === "boolean" ? { lite: item.lite } : {}),
      ...(item.toolMode ? { toolMode: item.toolMode } : {}),
      // Native Responses profile overrides (ignored by the chat/proxy profile).
      ...(typeof item.supportsParallelToolCalls === "boolean"
        ? { supportsParallelToolCalls: item.supportsParallelToolCalls }
        : {}),
      ...(inputModalities && inputModalities.length > 0
        ? { inputModalities }
        : {}),
      ...(baseInstructions ? { baseInstructions } : {}),
      ...(reasoningLevels && reasoningLevels.length > 0
        ? { reasoningLevels }
        : {}),
      ...(defaultReasoningLevel ? { defaultReasoningLevel } : {}),
    });
  }

  return normalized;
};

const normalizeCodexChatReasoningForSave = (
  value?: CodexChatReasoning,
): CodexChatReasoning | undefined => {
  const supportsEffort = value?.supportsEffort === true;
  const supportsThinking = value?.supportsThinking === true || supportsEffort;
  const hasExplicitConfig = value && Object.keys(value).length > 0;

  if (!supportsThinking && !supportsEffort) {
    return hasExplicitConfig
      ? {
          supportsThinking: false,
          supportsEffort: false,
          thinkingParam: "none",
          effortParam: "none",
          outputFormat: value?.outputFormat ?? "auto",
        }
      : undefined;
  }

  return {
    supportsThinking,
    supportsEffort,
    thinkingParam: supportsThinking
      ? (value?.thinkingParam ?? "thinking")
      : "none",
    effortParam: supportsEffort
      ? normalizeEnabledCodexChatEffortParam(value?.effortParam)
      : "none",
    effortValueMode: supportsEffort
      ? (value?.effortValueMode ?? "passthrough")
      : undefined,
    outputFormat: value?.outputFormat ?? "auto",
  };
};

/**
 * 表单里的 Stack 模型列表：行里配了就用它（空列表是用户清空了），没配是 `null`（跟着模型
 * 映射）。
 */
const initialClaudeStackRows = (
  models: ClaudeStackModel[] | undefined,
): ClaudeStackModelRow[] | null =>
  models ? models.map((model) => createClaudeStackModelRow(model)) : null;

const claudeModelWith1m = (entry: ClaudeStackModel): string =>
  setClaudeOneMMarker(entry.model, entry.oneM === true);

const syncClaudeConfigFromStackRows = (
  rawConfig: string,
  previousRows: ClaudeStackModelRow[],
  nextRows: ClaudeStackModelRow[],
): string => {
  let parsed: Record<string, unknown>;
  try {
    const obj = JSON.parse(rawConfig || "{}");
    parsed =
      obj && typeof obj === "object" && !Array.isArray(obj) ? { ...obj } : {};
  } catch {
    parsed = {};
  }

  const normalized = normalizeClaudeStackModels(nextRows);
  const prevNormalized = normalizeClaudeStackModels(previousRows);

  if (normalized.length > 0) {
    parsed.modelPicker = {
      replaceBuiltInOptions: true,
      options: normalized.map((entry) => ({
        model: claudeModelWith1m(entry),
        label: entry.displayName || entry.model,
      })),
    };
  } else {
    delete parsed.modelPicker;
  }

  const existingModelSettings =
    parsed.modelSettings &&
    typeof parsed.modelSettings === "object" &&
    !Array.isArray(parsed.modelSettings)
      ? { ...(parsed.modelSettings as Record<string, unknown>) }
      : {};

  // 先清理之前列表里有、现在删掉或改了 1M/阈值的模型上的 autoCompactWindow
  const nextIds = new Set(normalized.map((entry) => claudeModelWith1m(entry)));
  const touchedBases = new Set([
    ...prevNormalized.map((entry) => entry.model),
    ...normalized.map((entry) => entry.model),
  ]);
  for (const base of touchedBases) {
    for (const candidateKey of [base, `${base}[1m]`, `${base}[1M]`]) {
      if (nextIds.has(candidateKey)) continue;
      const entry = existingModelSettings[candidateKey];
      if (entry && typeof entry === "object" && !Array.isArray(entry)) {
        const cloned = { ...(entry as Record<string, unknown>) };
        delete cloned.autoCompactWindow;
        if (Object.keys(cloned).length === 0) {
          delete existingModelSettings[candidateKey];
        } else {
          existingModelSettings[candidateKey] = cloned;
        }
      }
    }
  }

  for (const entry of normalized) {
    const id = claudeModelWith1m(entry);
    const prevObj = existingModelSettings[id];
    const cloned =
      prevObj && typeof prevObj === "object" && !Array.isArray(prevObj)
        ? { ...(prevObj as Record<string, unknown>) }
        : {};
    if (entry.autoCompactWindow !== undefined && entry.autoCompactWindow > 0) {
      cloned.autoCompactWindow = entry.autoCompactWindow;
      existingModelSettings[id] = cloned;
    } else {
      delete cloned.autoCompactWindow;
      if (Object.keys(cloned).length === 0) {
        delete existingModelSettings[id];
      } else {
        existingModelSettings[id] = cloned;
      }
    }
  }

  if (Object.keys(existingModelSettings).length > 0) {
    parsed.modelSettings = existingModelSettings;
  } else {
    delete parsed.modelSettings;
  }

  return JSON.stringify(parsed, null, 2);
};

const asRecord = (value: unknown): Record<string, unknown> =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : {};

type LocalProxyRequestOverridesBuildResult = ReturnType<
  typeof buildLocalProxyRequestOverrides
>;

export interface ProviderFormProps {
  appId: AppId;
  providerId?: string;
  submitLabel: string;
  onSubmit: (values: ProviderFormValues) => Promise<void> | void;
  onCancel: () => void;
  onUniversalPresetSelect?: (preset: UniversalProviderPreset) => void;
  onManageUniversalProviders?: () => void;
  onManageAuthAccounts?: (target: AuthCenterTarget) => void;
  onSubmittingChange?: (isSubmitting: boolean) => void;
  onSubmitReadyChange?: (isReady: boolean) => void;
  /** Native account login supplies its own actions instead of the provider-save footer. */
  onAccountLoginChange?: (accountLogin: boolean) => void;
  initialData?: {
    name?: string;
    websiteUrl?: string;
    notes?: string;
    settingsConfig?: Record<string, unknown>;
    category?: ProviderCategory;
    meta?: ProviderMeta;
    icon?: string;
    iconColor?: string;
  };
  showButtons?: boolean;
  isProxyTakeover?: boolean;
  /**
   * Claude 新增：当前 live 去掉当前供应商的关键字段后的样子。预设的关键字段套在它上面
   * 显示，保存时其余部分的改动写进 live。
   */
  claudeLiveBase?: Record<string, unknown>;
  /**
   * Codex、Gemini CLI、Grok Build 新增：预设或模板投影到当前配置文件上之后的内容，保存时
   * 作为三方比较的底；投影进行中或失败时为 `null`。
   */
  onEditorBaseChange?: EditorBaseChange;
  /**
   * 从供应商页哪一格（直连 / 路由 / 聚合）打开的：Claude Code、Codex 按它选布局，在聚合那格
   * 打开就用聚合的简化表单。不传时按应用实际生效的模式。
   */
  modeView?: AppMode;
  /** 用不用聚合的简化表单：页头据此在应用名后标「聚合模式」。卸载时报 false */
  onStackLayoutChange?: (stackLayout: boolean) => void;
}

/**
 * Codex 配置编辑器要显示供应商名称。名称用 useWatch 在这里读：在 ProviderForm 里
 * form.watch("name") 会让整张表单跟着名称框的每次按键重渲染。
 */
function CodexConfigEditorWithName({
  control,
  ...props
}: Omit<ComponentProps<typeof CodexConfigEditor>, "providerName"> & {
  control: Control<ProviderFormData>;
}) {
  const providerName = useWatch({ control, name: "name" });
  return <CodexConfigEditor {...props} providerName={providerName} />;
}

export function ProviderForm(props: ProviderFormProps) {
  if (props.appId === "copilot") return <CopilotProviderForm {...props} />;
  if (props.appId === "claude-desktop") {
    return <ClaudeDesktopProviderForm {...props} />;
  }

  return <ProviderFormFull {...props} />;
}

function ProviderFormFull({
  appId,
  providerId,
  submitLabel,
  onSubmit,
  onCancel,
  onUniversalPresetSelect,
  onManageUniversalProviders,
  onManageAuthAccounts,
  onSubmittingChange,
  initialData,
  showButtons = true,
  isProxyTakeover = false,
  claudeLiveBase,
  onEditorBaseChange,
  modeView,
  onStackLayoutChange,
}: ProviderFormProps) {
  if (appId === "claude-desktop") {
    throw new Error("ProviderFormFull should not receive claude-desktop");
  }

  const { t } = useTranslation();
  const effectiveClaudePresets = useEffectiveClaudePresets();
  const effectiveCodexPresets = useEffectiveCodexPresets();
  const effectiveGeminiPresets = useEffectiveGeminiPresets();
  const isEditMode = Boolean(initialData);
  const initialCodexOfficialIdentity =
    appId === "codex" && initialData
      ? resolveCodexOfficialIdentity(appId, {
          id: providerId ?? "",
          category: initialData.category,
          meta: initialData.meta,
          settingsConfig: initialData.settingsConfig ?? {},
        })
      : null;
  const hasExistingCodexOfficialIdentity =
    initialCodexOfficialIdentity !== null &&
    initialCodexOfficialIdentity !== "api_key";

  const [selectedPresetId, setSelectedPresetId] = useState<string | null>(
    initialData ? null : "custom",
  );
  const [activePreset, setActivePreset] = useState<{
    id: string;
    category?: ProviderCategory;
    isPartner?: boolean;
    partnerPromotionKey?: string;
  } | null>(null);
  const [isEndpointModalOpen, setIsEndpointModalOpen] = useState(false);
  const [isCodexEndpointModalOpen, setIsCodexEndpointModalOpen] =
    useState(false);

  const [draftCustomEndpoints, setDraftCustomEndpoints] = useState<string[]>(
    () => {
      if (initialData) return [];
      return [];
    },
  );
  const [endpointAutoSelect, setEndpointAutoSelect] = useState<boolean>(
    () => initialData?.meta?.endpointAutoSelect ?? true,
  );
  const supportsFullUrl = appId === "claude" || appId === "codex";
  const [localIsFullUrl, setLocalIsFullUrl] = useState<boolean>(() => {
    if (!supportsFullUrl) return false;
    return initialData?.meta?.isFullUrl ?? false;
  });

  const { category } = useProviderCategory({
    appId,
    selectedPresetId,
    isEditMode,
    initialCategory:
      initialData?.category ??
      (hasExistingCodexOfficialIdentity ? "official" : undefined),
  });

  // 上面各个 state 的初始值已经按 initialData 算好；这里只在之后 initialData 换了时重新同步。
  // 挂载时再设一遍会因为新建的 {} / [] 让整张表单多渲染一轮（打开编辑页卡顿的一部分）。
  const stateSyncedFor = useRef({ appId, initialData, supportsFullUrl });
  useEffect(() => {
    const synced = stateSyncedFor.current;
    if (
      synced.appId === appId &&
      synced.initialData === initialData &&
      synced.supportsFullUrl === supportsFullUrl
    ) {
      return;
    }
    stateSyncedFor.current = { appId, initialData, supportsFullUrl };
    setSelectedPresetId(initialData ? null : "custom");
    setActivePreset(null);

    if (!initialData) {
      setDraftCustomEndpoints([]);
    }
    setEndpointAutoSelect(initialData?.meta?.endpointAutoSelect ?? true);
    setLocalIsFullUrl(
      supportsFullUrl ? (initialData?.meta?.isFullUrl ?? false) : false,
    );
    setSelectedGitHubAccountId(
      resolveManagedAccountId(initialData?.meta, "github_copilot"),
    );
    setSelectedCodexAccountId(
      resolveManagedAccountId(initialData?.meta, "codex_oauth"),
    );
    setHasValidCodexOfficialSelection(true);
    setCodexFastMode(initialData?.meta?.codexFastMode ?? false);
    setCodexChatReasoning(initialData?.meta?.codexChatReasoning ?? {});
    setClaudeReasoningEffort(
      toClaudeReasoningEffortChoice(initialData?.meta?.claudeReasoningEffort),
    );
    setPromptCacheRouting(initialData?.meta?.promptCacheRouting ?? "auto");
    setCustomUserAgent(initialData?.meta?.customUserAgent ?? "");
    setBillingMultiplier(initialData?.meta?.billingMultiplier ?? "");
    setLocalProxyHeadersOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.headers,
      ),
    );
    setLocalProxyBodyOverride(
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.body,
      ),
    );
    setUpstreamStreamMode(
      toUpstreamStreamModeChoice(initialData?.meta?.upstreamStreamMode),
    );
    setClaudeStackRows(initialClaudeStackRows(initialData?.meta?.stackModels));
    setClaudeCardSubagentReasoningEffort(
      initialData?.meta?.claudeSubagentReasoningEffort ?? "",
    );
  }, [appId, initialData, supportsFullUrl]);

  const defaultValues: ProviderFormData = useMemo(
    () => ({
      name: initialData?.name ?? "",
      websiteUrl: initialData?.websiteUrl ?? "",
      notes: initialData?.notes ?? "",
      settingsConfig: initialData?.settingsConfig
        ? JSON.stringify(initialData.settingsConfig, null, 2)
        : appId === "claude"
          ? JSON.stringify(
              overlayClaudeProviderFields(
                claudeLiveBase ?? {},
                withClaudeGatewayDefaults(
                  JSON.parse(CLAUDE_DEFAULT_CONFIG) as Record<string, unknown>,
                  "custom",
                ),
              ),
              null,
              2,
            )
          : appId === "codex"
            ? CODEX_DEFAULT_CONFIG
            : usesGeminiStyleForm(appId)
              ? GEMINI_DEFAULT_CONFIG
              : CLAUDE_DEFAULT_CONFIG,
      icon: initialData?.icon ?? "",
      iconColor: initialData?.iconColor ?? "",
    }),
    [initialData, appId, claudeLiveBase],
  );

  const form = useForm<ProviderFormData>({
    resolver: zodResolver(providerSchema),
    defaultValues,
    mode: "onSubmit",
  });
  const { isSubmitting } = form.formState;

  const handleSettingsConfigChange = useCallback(
    (config: string) => {
      if (form.getValues("settingsConfig") === config) {
        return;
      }
      form.setValue("settingsConfig", config);
    },
    [form],
  );

  // Event handlers must read the current settingsConfig instead of rebuilding
  // JSON from a render-time snapshot: the JSON editor writes through
  // form.setValue, and a snapshot taken during render can predate those edits.
  const getSettingsConfig = useCallback(
    () => form.getValues("settingsConfig"),
    [form],
  );

  const [localApiKeyField, setLocalApiKeyField] = useState<ClaudeApiKeyField>(
    () => {
      if (appId !== "claude") return "ANTHROPIC_AUTH_TOKEN";
      if (initialData?.meta?.apiKeyField) return initialData.meta.apiKeyField;
      // Infer from existing config env
      const env = (initialData?.settingsConfig as Record<string, unknown>)
        ?.env as Record<string, unknown> | undefined;
      if (env?.ANTHROPIC_API_KEY !== undefined) return "ANTHROPIC_API_KEY";
      return "ANTHROPIC_AUTH_TOKEN";
    },
  );

  // 软校验：收集"业务约束"类问题（空值/缺项），由用户决定是否仍要保存
  const [softIssues, setSoftIssues] = useState<string[] | null>(null);
  const [pendingFormValues, setPendingFormValues] =
    useState<ProviderFormData | null>(null);
  const [
    pendingLocalProxyRequestOverridesResult,
    setPendingLocalProxyRequestOverridesResult,
  ] = useState<LocalProxyRequestOverridesBuildResult | null>(null);
  // 确认框走的提交路径绕过了 react-hook-form 的 isSubmitting，单独追踪
  const [isConfirmSubmitting, setIsConfirmSubmitting] = useState(false);

  useEffect(() => {
    onSubmittingChange?.(isSubmitting || isConfirmSubmitting);
  }, [isSubmitting, isConfirmSubmitting, onSubmittingChange]);

  const {
    apiKey,
    handleApiKeyChange,
    showApiKey: shouldShowApiKey,
  } = useApiKeyState({
    initialConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    getConfig: getSettingsConfig,
    selectedPresetId,
    category,
    appType: appId,
    apiKeyField: appId === "claude" ? localApiKeyField : undefined,
  });

  const { baseUrl, handleClaudeBaseUrlChange } = useBaseUrlState({
    appType: appId,
    category,
    settingsConfig: form.getValues("settingsConfig"),
    codexConfig: "",
    onSettingsConfigChange: handleSettingsConfigChange,
    onCodexConfigChange: () => {},
    getSettingsConfig,
  });

  const {
    claudeModel,
    defaultHaikuModel,
    defaultHaikuModelName,
    defaultSonnetModel,
    defaultSonnetModelName,
    defaultOpusModel,
    defaultOpusModelName,
    defaultFableModel,
    defaultFableModelName,
    subagentModel,
    handleModelChange,
  } = useModelState({
    settingsConfig: form.getValues("settingsConfig"),
    onConfigChange: handleSettingsConfigChange,
    getSettingsConfig,
  });

  // Values used for submit-time validation/identity detection must come from
  // the current JSON editor contents, not stale hook state from the last render.
  const readSubmitTimeCredentials = useCallback(() => {
    const raw = getSettingsConfig() || "{}";
    let parsedBaseUrl: string | null = null;
    try {
      const parsed = JSON.parse(raw) as { env?: Record<string, unknown> };
      const candidate = parsed.env?.ANTHROPIC_BASE_URL;
      parsedBaseUrl = typeof candidate === "string" ? candidate.trim() : "";
    } catch {
      // The JSON validator will report malformed input; retain hook state for
      // the auxiliary checks until the user fixes it.
      parsedBaseUrl = null;
    }
    return {
      baseUrl: parsedBaseUrl ?? baseUrl,
      apiKey: parsedBaseUrl === null ? apiKey : getApiKeyFromConfig(raw, appId),
    };
  }, [apiKey, appId, baseUrl, getSettingsConfig]);

  const [localApiFormat, setLocalApiFormat] = useState<ClaudeApiFormat>(() => {
    if (appId !== "claude") return "anthropic";
    return initialData?.meta?.apiFormat ?? "anthropic";
  });

  const handleApiFormatChange = useCallback((format: ClaudeApiFormat) => {
    setLocalApiFormat(format);
  }, []);

  const handleApiKeyFieldChange = useCallback(
    (field: ClaudeApiKeyField) => {
      const prev = localApiKeyField;
      setLocalApiKeyField(field);

      // Swap the env key name in settingsConfig
      try {
        const raw = form.getValues("settingsConfig");
        const config = JSON.parse(raw || "{}");
        if (config?.env && prev in config.env) {
          const value = config.env[prev];
          delete config.env[prev];
          config.env[field] = value;
          const updated = JSON.stringify(config, null, 2);
          handleSettingsConfigChange(updated);
        }
      } catch {
        // ignore parse errors during editing
      }
    },
    [localApiKeyField, form, handleSettingsConfigChange],
  );

  // Copilot OAuth 认证状态（仅 Claude 应用需要）
  const {
    isAuthenticated: isCopilotAuthenticated,
    isStatusSuccess: isCopilotStatusSuccess,
    isStatusError: isCopilotStatusError,
    accounts: copilotAccounts,
  } = useCopilotAuth();

  // Codex OAuth 认证状态（ChatGPT Plus/Pro 反代）
  const {
    isAuthenticated: isCodexOauthAuthenticated,
    isStatusSuccess: isCodexOauthStatusSuccess,
    isStatusError: isCodexOauthStatusError,
    defaultAccountId: codexOauthDefaultAccountId,
    accounts: codexOauthAccounts,
  } = useCodexOauth();

  // 选中的 GitHub 账号 ID（多账号支持）
  const [selectedGitHubAccountId, setSelectedGitHubAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "github_copilot"));

  // 选中的 ChatGPT 账号 ID（Codex OAuth 多账号支持）
  const [selectedCodexAccountId, setSelectedCodexAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "codex_oauth"));
  const [hasValidCodexOfficialSelection, setHasValidCodexOfficialSelection] =
    useState(true);
  // Antigravity 第三方卡的网关选项（行的 `gateway` 对象：协议、模型 ID、CA 证书）
  const [agyGateway, setAgyGateway] = useState<AgyGatewayDraft>(() =>
    agyGatewayFromSettings(initialData?.settingsConfig),
  );
  const agyGatewayRef = useRef(agyGateway);
  agyGatewayRef.current = agyGateway;
  // 备份按 id 记录的模型行代理元数据（effortVariants / defaultEffort / supportsImages / rowId）：
  // 底部 JSON 编辑器逐键暂改短 modelId 时不清理，上方表单显式删行/改名时同步移除对应 id。
  const agyModelMetaBackupRef = useRef<Map<string, AgyModelRow> | null>(null);
  if (agyModelMetaBackupRef.current === null) {
    const initialBackup = new Map<string, AgyModelRow>();
    for (const row of agyGateway.models) {
      const id = row.id.trim();
      if (id && !initialBackup.has(id)) initialBackup.set(id, row);
    }
    agyModelMetaBackupRef.current = initialBackup;
  }
  const syncAgyModelMetaBackup = useCallback(
    (
      prevModels: readonly AgyModelRow[],
      nextModels: readonly AgyModelRow[],
    ) => {
      const backup = agyModelMetaBackupRef.current;
      if (!backup) return;
      const nextIds = new Set(
        nextModels.map((row) => row.id.trim()).filter(Boolean),
      );
      for (const prev of prevModels) {
        const prevId = prev.id.trim();
        if (prevId && !nextIds.has(prevId)) backup.delete(prevId);
      }
      for (const row of nextModels) {
        const id = row.id.trim();
        if (id) backup.set(id, row);
      }
    },
    [],
  );
  const replaceAgyModelMetaBackup = useCallback(
    (nextModels: readonly AgyModelRow[]) => {
      const backup = agyModelMetaBackupRef.current;
      if (!backup) return;
      backup.clear();
      for (const row of nextModels) {
        const id = row.id.trim();
        if (id && !backup.has(id)) backup.set(id, row);
      }
    },
    [],
  );
  const handleAgyGatewayChange = useCallback(
    (next: AgyGatewayDraft) => {
      const prev = agyGatewayRef.current;
      agyGatewayRef.current = next;
      syncAgyModelMetaBackup(prev.models, next.models);
      setAgyGateway(next);
    },
    [syncAgyModelMetaBackup],
  );
  // Antigravity 官方卡绑定的授权中心账号；null = 跟着 agy 当前的登录
  const [selectedAgyAccountId, setSelectedAgyAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "agy_oauth"));
  // Claude 官方卡绑定的 Claude 官方账号；null = 默认登录（~/.claude）
  const [selectedClaudeAccountId, setSelectedClaudeAccountId] = useState<
    string | null
  >(() => resolveManagedAccountId(initialData?.meta, "claude_official"));
  const [codexFastMode, setCodexFastMode] = useState<boolean>(
    () => initialData?.meta?.codexFastMode ?? false,
  );
  const [codexChatReasoning, setCodexChatReasoning] =
    useState<CodexChatReasoning>(
      () => initialData?.meta?.codexChatReasoning ?? {},
    );
  const [claudeReasoningEffort, setClaudeReasoningEffort] =
    useState<ClaudeReasoningEffortChoice>(() =>
      toClaudeReasoningEffortChoice(initialData?.meta?.claudeReasoningEffort),
    );
  const [promptCacheRouting, setPromptCacheRouting] =
    useState<PromptCacheRoutingMode>(
      () => initialData?.meta?.promptCacheRouting ?? "auto",
    );
  const [customUserAgent, setCustomUserAgent] = useState<string>(
    () => initialData?.meta?.customUserAgent ?? "",
  );
  const [billingMultiplier, setBillingMultiplier] = useState(
    initialData?.meta?.billingMultiplier ?? "",
  );
  // 只有走本地路由的应用记得到按供应商的花费；官方卡的花费跟单价无关，不显示。
  const supportsBillingMultiplier =
    appHas(appId, "localProxy") && category !== "official";
  const [localProxyHeadersOverride, setLocalProxyHeadersOverride] =
    useState<string>(() =>
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.headers,
      ),
    );
  const [localProxyBodyOverride, setLocalProxyBodyOverride] = useState<string>(
    () =>
      formatRequestOverrideObject(
        initialData?.meta?.localProxyRequestOverrides?.body,
      ),
  );
  const [upstreamStreamMode, setUpstreamStreamMode] =
    useState<UpstreamStreamModeChoice>(() =>
      toUpstreamStreamModeChoice(initialData?.meta?.upstreamStreamMode),
    );
  // Stack 模式：Claude Code 的模型列表存在 meta.stackModels；Codex 复用模型目录。`null` 表示
  // 没配列表，显示（后端也按它发布）模型映射里的模型，跟着映射变；动过列表才存。
  const [claudeStackRows, setClaudeStackRows] = useState<
    ClaudeStackModelRow[] | null
  >(() => initialClaudeStackRows(initialData?.meta?.stackModels));
  // 按行里实际写的映射算（和后端一样），不用 useModelState 回填过的值。
  const claudeSettingsConfig =
    appId === "claude" ? form.watch("settingsConfig") : "";
  const mappedClaudeStackRows = useMemo(() => {
    let parsed: Record<string, unknown> | undefined;
    try {
      parsed = asRecord(JSON.parse(claudeSettingsConfig || "{}"));
    } catch {
      parsed = undefined;
    }
    return claudeModelsFromConfig(parsed).map((model) =>
      createClaudeStackModelRow(model),
    );
  }, [claudeSettingsConfig]);
  const shownClaudeStackRows = claudeStackRows ?? mappedClaudeStackRows;
  // 卡片子代理配置：从底部 JSON 实时派生三个 env 字段（用户在 JSON 里直接改也会同步到上方控件）。
  const claudeCardSubagentEnv = useMemo(() => {
    let parsed: Record<string, unknown> | undefined;
    try {
      parsed = asRecord(JSON.parse(claudeSettingsConfig || "{}"));
    } catch {
      parsed = undefined;
    }
    const env = asRecord(parsed?.env);
    const subagentModel =
      typeof env.CLAUDE_CODE_SUBAGENT_MODEL === "string"
        ? env.CLAUDE_CODE_SUBAGENT_MODEL.trim()
        : "";
    return {
      subagentModel,
      force:
        env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE === "1" ||
        env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE === 1,
      disableFork:
        env.CLAUDE_CODE_FORK_SUBAGENT === "0" ||
        env.CLAUDE_CODE_FORK_SUBAGENT === 0,
    };
  }, [claudeSettingsConfig]);

  // 回写卡片 env：value 为 undefined 时删除该键，空对象时删掉整个 env。
  const writeClaudeCardSubagentEnv = useCallback(
    (key: string, value: string | undefined) => {
      try {
        const raw = form.getValues("settingsConfig");
        const config = asRecord(JSON.parse(raw || "{}"));
        const env = asRecord(config.env);
        if (value === undefined) {
          delete env[key];
        } else {
          env[key] = value;
        }
        if (Object.keys(env).length > 0) {
          config.env = env;
        } else {
          delete config.env;
        }
        form.setValue("settingsConfig", JSON.stringify(config, null, 2), {
          shouldDirty: true,
        });
      } catch {
        // 半截非法 JSON 时不动配置，等用户把 JSON 修好。
      }
    },
    [form],
  );

  const handleCardSubagentModelChange = useCallback(
    (value: string) =>
      writeClaudeCardSubagentEnv(
        "CLAUDE_CODE_SUBAGENT_MODEL",
        value || undefined,
      ),
    [writeClaudeCardSubagentEnv],
  );
  const handleCardSubagentModelForceChange = useCallback(
    (checked: boolean) =>
      writeClaudeCardSubagentEnv(
        "CLAUDE_CODE_SUBAGENT_MODEL_FORCE",
        checked ? "1" : undefined,
      ),
    [writeClaudeCardSubagentEnv],
  );
  const handleCardSubagentDisableForkChange = useCallback(
    (checked: boolean) =>
      writeClaudeCardSubagentEnv(
        "CLAUDE_CODE_FORK_SUBAGENT",
        checked ? "0" : undefined,
      ),
    [writeClaudeCardSubagentEnv],
  );
  // 子代理思考强度存在 meta 里（只影响本地代理改写），选「跟随默认」时清空。
  const [
    claudeCardSubagentReasoningEffort,
    setClaudeCardSubagentReasoningEffort,
  ] = useState<string>(
    () => initialData?.meta?.claudeSubagentReasoningEffort ?? "",
  );
  // 列表变更时同步更新卡片 JSON：modelPicker 与 modelSettings.<id>.autoCompactWindow（不触碰 env.ANTHROPIC_MODEL）。
  const handleClaudeStackRowsChange = (rows: ClaudeStackModelRow[]) => {
    setClaudeStackRows(rows);
    const nextConfig = syncClaudeConfigFromStackRows(
      form.getValues("settingsConfig"),
      shownClaudeStackRows,
      rows,
    );
    form.setValue("settingsConfig", nextConfig, { shouldDirty: true });
  };

  // 聚合模式下 Claude Code / Codex 的第三方供应商用简化面板（连接 + 模型列表 + 高级）；
  // 两种布局共用同一份表单状态，完整表单从直连 / 路由那格打开。
  const { data: appModeView } = useAppMode(
    appId,
    appId === "claude" || appId === "codex",
  );
  // 应用实际在直连时，非原生上游格式发不出请求：正在直连用的这张卡一保存就坏，别的卡切不过去。
  // 按实际模式判断，不看从哪一格打开。
  const directModeFormatNotice: DirectModeFormatNotice | undefined =
    appModeView?.mode === "direct"
      ? providerId && providerId === appModeView.directProviderId
        ? "inUse"
        : "switch"
      : undefined;

  const {
    codexAuth,
    codexConfig,
    codexApiKey,
    codexBaseUrl,
    codexModel,
    codexSubagentModel,
    codexSubagentReasoningEffort,
    codexAgentMaxThreads,
    codexMultiAgentV2Total,
    codexCatalogModels,
    codexAutoReviewModel,
    codexAuthError,
    setCodexAuth,
    setCodexConfig,
    setCodexCatalogModels,
    setCodexAutoReviewModel,
    handleCodexApiKeyChange,
    handleCodexBaseUrlChange,
    handleCodexModelChange,
    handleCodexSubagentModelChange,
    handleCodexSubagentReasoningEffortChange,
    handleCodexAgentMaxThreadsChange,
    handleCodexConfigChange: originalHandleCodexConfigChange,
    resetCodexConfig,
  } = useCodexConfigState({ initialData });

  const initialCodexApiFormat: CodexApiFormat =
    initialData?.meta?.providerType === "github_copilot"
      ? "openai_responses"
      : initialData?.meta?.apiFormat === "openai_chat"
        ? "openai_chat"
        : initialData?.meta?.apiFormat === "anthropic"
          ? "anthropic"
          : initialData?.meta?.apiFormat === "gemini_native"
            ? "gemini_native"
            : initialData?.meta?.apiFormat === "openai_responses"
              ? "openai_responses"
              : (codexApiFormatFromWireApi(
                  extractCodexWireApi(
                    typeof initialData?.settingsConfig?.config === "string"
                      ? initialData.settingsConfig.config
                      : "",
                  ),
                ) ?? "openai_responses");

  const initialCodexCopilotApiFormat =
    initialData?.meta?.codexCopilotApiFormat ?? "auto";
  const [localCodexApiFormat, setLocalCodexApiFormat] =
    useState<CodexApiFormat>(initialCodexApiFormat);
  // Preserve future selections verbatim unless the user changes the format.
  const [codexCopilotApiFormat, setCodexCopilotApiFormat] = useState(
    initialCodexCopilotApiFormat,
  );
  const effectiveCodexCopilotApiFormat: CodexCopilotApiFormat =
    codexCopilotApiFormat === "openai_chat" ||
    codexCopilotApiFormat === "openai_responses"
      ? codexCopilotApiFormat
      : "auto";

  // Auth-field choice for the Anthropic Messages upstream (defaults to the Bearer form)
  const initialCodexAnthropicAuthField: ClaudeApiKeyField =
    initialData?.meta?.apiKeyField === "ANTHROPIC_API_KEY"
      ? "ANTHROPIC_API_KEY"
      : "ANTHROPIC_AUTH_TOKEN";
  const [localCodexAnthropicAuthField, setLocalCodexAnthropicAuthField] =
    useState<ClaudeApiKeyField>(initialCodexAnthropicAuthField);

  // Emulate the Claude Code client: off by default, enabled only when the user explicitly turns it on (true)
  const [localCodexImpersonateClaudeCode, setLocalCodexImpersonateClaudeCode] =
    useState<boolean>(initialData?.meta?.impersonateClaudeCode === true);

  // Codex → Anthropic output ceiling override (empty string = use the 32000 default).
  // Kept as a string so the numeric input can be cleared; parsed on save.
  const [localCodexMaxOutputTokens, setLocalCodexMaxOutputTokens] =
    useState<string>(
      typeof initialData?.meta?.maxOutputTokens === "number" &&
        initialData.meta.maxOutputTokens > 0
        ? String(initialData.meta.maxOutputTokens)
        : "",
    );

  const {
    configError: codexConfigError,
    debouncedValidate,
    validateToml: validateCodexToml,
  } = useCodexTomlValidation();

  const handleCodexConfigChange = useCallback(
    (value: string) => {
      originalHandleCodexConfigChange(value);
      debouncedValidate(value);
    },
    [originalHandleCodexConfigChange, debouncedValidate],
  );

  // Codex always speaks Responses to the proxy, regardless of upstream selection.
  const ensureCodexResponsesWireApi = useCallback(() => {
    setCodexConfig((prev) => {
      const updated = setCodexWireApi(prev, "responses");
      debouncedValidate(updated);
      return updated;
    });
  }, [setCodexConfig, debouncedValidate]);

  const handleCodexApiFormatChange = useCallback(
    (format: CodexApiFormat) => {
      setLocalCodexApiFormat(format);
      ensureCodexResponsesWireApi();
    },
    [ensureCodexResponsesWireApi],
  );

  const handleCodexCopilotApiFormatChange = useCallback(
    (format: CodexCopilotApiFormat) => {
      setCodexCopilotApiFormat(format);
      ensureCodexResponsesWireApi();
    },
    [ensureCodexResponsesWireApi],
  );

  // 新增：预设或模板投影到当前配置文件上显示。每次重置显示内容都要重新投影，否则保存时
  // 三方比较的底和显示内容对不上。
  const { projectDraft } = useDraftEditorProjection(appId, onEditorBaseChange);
  const projectCodexDraft = useCallback(
    (
      auth: Record<string, unknown>,
      config: string,
      category?: string,
      meta?: ProviderMeta,
    ) =>
      projectDraft(
        { auth, config },
        category,
        (shown) =>
          setCodexConfig(typeof shown.config === "string" ? shown.config : ""),
        meta,
      ),
    [projectDraft, setCodexConfig],
  );

  useEffect(() => {
    if (appId === "codex" && !initialData && selectedPresetId === "custom") {
      const template = getCodexCustomTemplate();
      resetCodexConfig(template.auth, template.config);
      setCodexChatReasoning({});
      setPromptCacheRouting("auto");
      projectCodexDraft(template.auth, template.config);
    }
  }, [
    appId,
    initialData,
    selectedPresetId,
    resetCodexConfig,
    projectCodexDraft,
  ]);

  // useForm 已经用 defaultValues 初始化过；只在它之后变了时 reset，挂载时 reset 会多渲染一轮
  const formResetFor = useRef(defaultValues);
  useEffect(() => {
    if (formResetFor.current === defaultValues) return;
    formResetFor.current = defaultValues;
    form.reset(defaultValues);
  }, [defaultValues, form]);

  const presetCategoryLabels: Record<string, string> = useMemo(
    () => ({
      official: t("providerForm.categoryOfficial", {
        defaultValue: "官方",
      }),
      cn_official: t("providerForm.categoryCnOfficial", {
        defaultValue: "国内官方",
      }),
      aggregator: t("providerForm.categoryAggregation", {
        defaultValue: "聚合服务",
      }),
      third_party: t("providerForm.categoryThirdParty", {
        defaultValue: "第三方",
      }),
    }),
    [t],
  );

  const presetEntries = useMemo(() => {
    // 先编号再过滤 hidden：id 里的序号是原数组下标，AddProviderDialog /
    // useProviderCategory 按它回查预设，先过滤会让隐藏项之后的预设全部错位
    if (appId === "codex") {
      return effectiveCodexPresets
        .map<PresetEntry>((preset, index) => ({
          id: `codex-${index}`,
          preset,
        }))
        .filter((entry) => !(entry.preset as CodexProviderPreset).hidden);
    } else if (usesGeminiStyleForm(appId)) {
      return effectiveGeminiPresets
        .map<PresetEntry>((preset, index) => ({
          id: `gemini-${index}`,
          preset,
        }))
        .filter((entry) => !(entry.preset as GeminiProviderPreset).hidden);
    }
    return effectiveClaudePresets
      .map<PresetEntry>((preset, index) => ({
        id: `claude-${index}`,
        preset,
      }))
      .filter((entry) => !(entry.preset as ProviderPreset).hidden);
  }, [
    appId,
    effectiveClaudePresets,
    effectiveCodexPresets,
    effectiveGeminiPresets,
  ]);

  const selectedPresetEntry = useMemo(
    () =>
      selectedPresetId && selectedPresetId !== "custom"
        ? (presetEntries.find((entry) => entry.id === selectedPresetId) ?? null)
        : null,
    [presetEntries, selectedPresetId],
  );
  const presetProviderType = getPresetProviderType(selectedPresetEntry?.preset);
  const initialProviderType = initialData?.meta?.providerType;
  const hasManagedCopilotIdentity =
    presetProviderType === "github_copilot" ||
    initialProviderType === "github_copilot";
  const isCopilotProvider =
    (appId === "codex" && hasManagedCopilotIdentity) ||
    (appId === "claude" &&
      (hasManagedCopilotIdentity || baseUrl.includes("githubcopilot.com")));
  // Auto can select Chat per request, so retain Chat-only options for that path.
  const isCodexChatFormat = isCopilotProvider
    ? effectiveCodexCopilotApiFormat !== "openai_responses"
    : localCodexApiFormat === "openai_chat";
  const isClaudeCodexOauthProvider =
    appId === "claude" &&
    (presetProviderType === "codex_oauth" ||
      initialProviderType === "codex_oauth");
  const wasCodexOfficialManagedOauthBound =
    appId === "codex" &&
    Boolean(resolveManagedAccountId(initialData?.meta, "codex_oauth"));
  const isCodexOfficialProvider =
    appId === "codex" &&
    (hasExistingCodexOfficialIdentity ||
      wasCodexOfficialManagedOauthBound ||
      (presetProviderType === "codex_oauth" &&
        selectedPresetEntry?.preset.category === "official"));
  const isCodexOfficialManagedOauthBound =
    isCodexOfficialProvider && Boolean(selectedCodexAccountId);
  // 在聚合那格打开（没给就看应用实际是否在聚合模式）时，新增 / 编辑用聚合的简化表单
  const useStackLayout =
    (modeView ?? appModeView?.mode) === "stack" &&
    (appId === "claude" || appId === "codex") &&
    category !== "official" &&
    !isCodexOfficialProvider;
  useEffect(() => {
    onStackLayoutChange?.(useStackLayout);
    return () => onStackLayoutChange?.(false);
  }, [useStackLayout, onStackLayoutChange]);
  const requiresExplicitCodexOfficialSelection =
    isCodexOfficialProvider && !hasValidCodexOfficialSelection;
  const requiresCodexOauthLogin =
    isClaudeCodexOauthProvider || isCodexOfficialManagedOauthBound;

  const {
    templateValues,
    templateValueEntries,
    selectedPreset: templatePreset,
    handleTemplateValueChange,
    validateTemplateValues,
  } = useTemplateValues({
    selectedPresetId: appId === "claude" ? selectedPresetId : null,
    presetEntries: appId === "claude" ? presetEntries : [],
    settingsConfig: form.getValues("settingsConfig"),
    getSettingsConfig,
    onConfigChange: handleSettingsConfigChange,
  });

  const {
    geminiEnv,
    geminiConfig,
    configError: geminiConfigError,
    geminiApiKey,
    geminiBaseUrl,
    geminiModel,
    handleGeminiApiKeyChange: originalHandleGeminiApiKeyChange,
    handleGeminiBaseUrlChange: originalHandleGeminiBaseUrlChange,
    handleGeminiModelChange: originalHandleGeminiModelChange,
    resetGeminiConfig,
    envStringToObj,
  } = useGeminiConfigState({
    initialData: usesGeminiStyleForm(appId) ? initialData : undefined,
    preferConfigModel: appId === "agy",
  });

  // Antigravity：共享纯函数构造草稿行，保证 useMemo 与底部 JSON 编辑器 onChange 传给
  // markProjectedDraft 的对象键序与 JSON.stringify 输出完全一致。
  const buildAgyDraftRow = useCallback(
    (
      envText: string,
      configText: string,
      currentCategory: string | undefined,
      gatewayDraft: AgyGatewayDraft,
    ): Record<string, unknown> | null => {
      try {
        const row: Record<string, unknown> = {
          env: envStringToObj(envText),
          config: configText.trim() ? JSON.parse(configText) : {},
        };
        const gateway =
          currentCategory !== "official"
            ? agyGatewayToSettings(gatewayDraft)
            : undefined;
        if (gateway) row.gateway = gateway;
        return row;
      } catch {
        return null;
      }
    },
    [envStringToObj],
  );
  // Antigravity：表单现在的行（不含编辑器投影），用来重新投影底部的 config.json
  const agyDraftRow = useMemo(
    () =>
      appId === "agy"
        ? buildAgyDraftRow(geminiEnv, geminiConfig, category, agyGateway)
        : null,
    [appId, buildAgyDraftRow, geminiEnv, geminiConfig, category, agyGateway],
  );
  const [agyLiveConfig, setAgyLiveConfig, markAgyProjectedDraft] =
    useAgyLiveConfig({
      enabled: appId === "agy",
      initialSettings: initialData?.settingsConfig,
      draftRow: agyDraftRow,
      category,
    });
  const handleAgyLiveConfigChange = useCallback(
    (nextText: string) => {
      setAgyLiveConfig(nextText);
      if (category === "official") return;
      const merged = mergeAgyModelsFromLiveConfig(
        agyGateway,
        nextText,
        agyModelMetaBackupRef.current ?? undefined,
      );
      if (merged !== agyGateway) {
        agyGatewayRef.current = merged;
        setAgyGateway(merged);
        markAgyProjectedDraft(
          buildAgyDraftRow(geminiEnv, geminiConfig, category, merged),
        );
      }
    },
    [
      setAgyLiveConfig,
      category,
      agyGateway,
      markAgyProjectedDraft,
      buildAgyDraftRow,
      geminiEnv,
      geminiConfig,
    ],
  );
  const agyLiveConfigError =
    agyLiveConfig.trim() && !parseAgyLiveConfig(agyLiveConfig)
      ? t("provider.form.agy.configJsonInvalid")
      : "";

  const projectGeminiDraft = useCallback(
    (
      env: Record<string, unknown>,
      config: Record<string, unknown>,
      category?: string,
    ) =>
      projectDraft({ env, config }, category, (shown) => {
        resetGeminiConfig(asRecord(shown.env), asRecord(shown.config));
        if (appId === "agy") setAgyLiveConfig(agyLiveConfigText(shown));
      }),
    [appId, projectDraft, resetGeminiConfig, setAgyLiveConfig],
  );
  // resetGeminiConfig 随编辑内容变，不能放进下面的依赖，否则每次编辑都会重新投影、冲掉
  // 输入；只在打开和切回「自定义」时投影。
  const projectGeminiDraftRef = useRef(projectGeminiDraft);
  projectGeminiDraftRef.current = projectGeminiDraft;

  useEffect(() => {
    if (
      usesGeminiStyleForm(appId) &&
      !initialData &&
      selectedPresetId === "custom"
    ) {
      projectGeminiDraftRef.current({}, {});
    }
  }, [appId, initialData, selectedPresetId]);

  const updateGeminiEnvField = useCallback(
    (
      key: "GEMINI_API_KEY" | "GOOGLE_GEMINI_BASE_URL" | "GEMINI_MODEL",
      value: string,
    ) => {
      try {
        const config = JSON.parse(form.getValues("settingsConfig") || "{}") as {
          env?: Record<string, unknown>;
        };
        if (!config.env || typeof config.env !== "object") {
          config.env = {};
        }
        config.env[key] = value;
        handleSettingsConfigChange(JSON.stringify(config, null, 2));
      } catch {}
    },
    [form, handleSettingsConfigChange],
  );

  const handleGeminiApiKeyChange = useCallback(
    (key: string) => {
      originalHandleGeminiApiKeyChange(key);
      updateGeminiEnvField("GEMINI_API_KEY", key.trim());
    },
    [originalHandleGeminiApiKeyChange, updateGeminiEnvField],
  );

  const handleGeminiBaseUrlChange = useCallback(
    (url: string) => {
      originalHandleGeminiBaseUrlChange(url);
      updateGeminiEnvField("GOOGLE_GEMINI_BASE_URL", url.trim());
    },
    [originalHandleGeminiBaseUrlChange, updateGeminiEnvField],
  );

  const handleGeminiModelChange = useCallback(
    (model: string) => {
      originalHandleGeminiModelChange(model);
      updateGeminiEnvField("GEMINI_MODEL", model.trim());
    },
    [originalHandleGeminiModelChange, updateGeminiEnvField],
  );

  const shouldApplyLocalProxyRequestOverrides =
    (appId === "claude" || appId === "codex") && category !== "official";

  const [saveErrors, setSaveErrors] = useState<string[]>([]);
  const handleSubmit = async (values: ProviderFormData) => {
    const hardIssues: string[] = [];
    setSaveErrors([]);
    if (usesGeminiStyleForm(appId) && geminiConfigError) {
      hardIssues.push(t("providerForm.configJsonError"));
    }
    if (appId === "codex" && !validateCodexToml(codexConfig ?? "")) {
      hardIssues.push(t("providerForm.configTomlError"));
    }
    if (
      supportsBillingMultiplier &&
      !isValidBillingMultiplier(billingMultiplier)
    ) {
      hardIssues.push(
        t("providerForm.billingMultiplierInvalid", {
          defaultValue:
            "Enter a decimal from 0 to 1000, or leave blank for 1×.",
        }),
      );
    }
    const overridesResult = shouldApplyLocalProxyRequestOverrides
      ? buildLocalProxyRequestOverrides(
          localProxyHeadersOverride,
          localProxyBodyOverride,
        )
      : {};
    if (overridesResult.error) {
      hardIssues.push(
        t("providerForm.localProxyRequestOverridesInvalid", {
          defaultValue: `本地代理请求覆盖格式错误：${overridesResult.error}`,
          error: overridesResult.error,
        }),
      );
    }

    if (agyLiveConfigError) {
      hardIssues.push(agyLiveConfigError);
    }

    // agy 收到不合要求的上下文 / 输出上限时每次对话都报错，保存前拦下（先合并底部 JSON 的 models.list）
    const effectiveAgyGateway =
      appId === "agy" && category !== "official"
        ? mergeAgyModelsFromLiveConfig(
            agyGateway,
            agyLiveConfig,
            agyModelMetaBackupRef.current ?? undefined,
          )
        : agyGateway;
    const agyIssue =
      appId === "agy" && category !== "official"
        ? agyGatewayIssue(effectiveAgyGateway)
        : null;
    if (agyIssue) {
      hardIssues.push(
        t("provider.form.agy.modelIssue", {
          model: agyIssue.model,
          reason: t(AGY_MODEL_ISSUE_KEYS[agyIssue.issue]),
        }),
      );
    }

    // 软性问题（业务约束，用户可选择仍要保存）
    const issues: string[] = [];

    // 模板变量未填：A 类（空值）
    if (appId === "claude" && templateValueEntries.length > 0) {
      const validation = validateTemplateValues();
      if (!validation.isValid && validation.missingField) {
        issues.push(
          t("providerForm.fillParameter", {
            label: validation.missingField.label,
            defaultValue: `请填写 ${validation.missingField.label}`,
          }),
        );
      }
    }

    // 供应商名空：A 类
    if (!values.name.trim()) {
      issues.push(
        t("providerForm.fillSupplierName", {
          defaultValue: "请填写供应商名称",
        }),
      );
    }

    const { baseUrl: submitBaseUrl, apiKey: submitApiKey } =
      readSubmitTimeCredentials();
    // Same rule as isCopilotProvider, but with the submit-time base URL.
    const isCopilotProviderAtSubmit =
      (appId === "codex" && hasManagedCopilotIdentity) ||
      (appId === "claude" &&
        (hasManagedCopilotIdentity ||
          submitBaseUrl.includes("githubcopilot.com")));

    // OAuth 未登录：B 类（token 根本不存在，保存了也没法建立）
    if (isCopilotProviderAtSubmit && isCopilotStatusError) {
      hardIssues.push(
        t("copilot.statusLoadFailed", {
          defaultValue: "无法加载 GitHub Copilot 账号状态，请重试。",
        }),
      );
    } else if (isCopilotProviderAtSubmit && !isCopilotStatusSuccess) {
      hardIssues.push(
        t("copilot.statusLoading", {
          defaultValue: "正在加载 GitHub Copilot 账号状态，请稍后再试。",
        }),
      );
    } else if (isCopilotProviderAtSubmit && !isCopilotAuthenticated) {
      hardIssues.push(
        t("copilot.loginRequired", {
          defaultValue: "请先登录 GitHub Copilot",
        }),
      );
    }
    if (requiresExplicitCodexOfficialSelection) {
      hardIssues.push(
        t("codexOauth.explicitSelectionRequired", {
          defaultValue: "请先选择登录方式",
        }),
      );
    }
    if (requiresCodexOauthLogin && isCodexOauthStatusError) {
      hardIssues.push(
        t("codexOauth.statusLoadFailed", {
          defaultValue: "无法加载 ChatGPT 账号状态，请重试。",
        }),
      );
    } else if (requiresCodexOauthLogin && !isCodexOauthStatusSuccess) {
      hardIssues.push(
        t("codexOauth.statusLoading", {
          defaultValue: "正在加载 ChatGPT 账号状态，请稍后再试。",
        }),
      );
    } else if (requiresCodexOauthLogin && !isCodexOauthAuthenticated) {
      hardIssues.push(
        t("codexOauth.loginRequired", {
          defaultValue: "请先登录 ChatGPT 账号",
        }),
      );
    }

    const selectedAccountExists = (
      accountId: string | null,
      accounts: Array<{ id: string }>,
    ) =>
      accountId === null ||
      accounts.some((account) => account.id === accountId);
    const selectedCodexAccountIsUsable = (accountId: string | null) => {
      const effectiveAccountId =
        accountId ??
        codexOauthDefaultAccountId ??
        codexOauthAccounts.find((account) => account.is_default)?.id ??
        codexOauthAccounts[0]?.id;
      return (
        !!effectiveAccountId &&
        codexOauthAccounts.some(
          (account) =>
            account.id === effectiveAccountId && !account.reauth_required,
        )
      );
    };
    if (
      isCopilotProviderAtSubmit &&
      isCopilotStatusSuccess &&
      isCopilotAuthenticated &&
      !selectedAccountExists(selectedGitHubAccountId, copilotAccounts)
    ) {
      hardIssues.push(
        t("managedAuth.selectedAccountUnavailable", {
          defaultValue: "已绑定账号不存在，请重新选择账号",
        }),
      );
    }
    if (
      requiresCodexOauthLogin &&
      isCodexOauthStatusSuccess &&
      isCodexOauthAuthenticated &&
      !selectedCodexAccountIsUsable(selectedCodexAccountId)
    ) {
      hardIssues.push(
        t("managedAuth.selectedAccountNeedsReauth", {
          defaultValue: "已绑定账号不存在或需要重新登录",
        }),
      );
    }

    // 非官方供应商端点 / API Key 空：A 类
    // cloud_provider（如 Bedrock）通过模板变量处理认证，跳过通用校验
    if (category !== "official" && category !== "cloud_provider") {
      if (appId === "claude") {
        if (!isClaudeCodexOauthProvider && !submitBaseUrl.trim()) {
          issues.push(
            t("providerForm.endpointRequired", {
              defaultValue: "非官方供应商请填写 API 端点",
            }),
          );
        }
        if (
          !isCopilotProviderAtSubmit &&
          !isClaudeCodexOauthProvider &&
          !submitApiKey.trim()
        ) {
          issues.push(
            t("providerForm.apiKeyRequired", {
              defaultValue: "非官方供应商请填写 API Key",
            }),
          );
        }
      } else if (appId === "codex") {
        // 托管 OAuth 预设（Copilot）：端点由 adapter 硬定向、token 由代理注入，
        // 两项都不需要用户填写
        if (!isCopilotProvider && !codexBaseUrl.trim()) {
          issues.push(
            t("providerForm.endpointRequired", {
              defaultValue: "非官方供应商请填写 API 端点",
            }),
          );
        }
        if (!isCopilotProvider && !codexApiKey.trim()) {
          issues.push(
            t("providerForm.apiKeyRequired", {
              defaultValue: "非官方供应商请填写 API Key",
            }),
          );
        }
      }
      // Stack 布局：一个模型都没有的供应商加进 Stack 后不会出现在模型选择器里。
      if (useStackLayout) {
        const hasNoModels =
          appId === "claude"
            ? normalizeClaudeStackModels(shownClaudeStackRows).length === 0
            : normalizeCodexCatalogModelsForSave(codexCatalogModels).length ===
                0 && !extractCodexModelName(codexConfig ?? "");
        if (hasNoModels) {
          issues.push(
            t("providerForm.stackLayout.noModels", {
              defaultValue:
                "模型列表为空：把这家加入聚合后，模型选择器里不会多出它的模型",
            }),
          );
        }
      }
      if (usesGeminiStyleForm(appId)) {
        // agy 只填 Key 不填地址是合法用法（走 Google 默认 API）；不填 Key 的登录模式就是官方卡，
        // 不该再存一张非官方的。
        if (appId !== "agy" && !geminiBaseUrl.trim()) {
          issues.push(
            t("providerForm.endpointRequired", {
              defaultValue: "非官方供应商请填写 API 端点",
            }),
          );
        }
        if (!geminiApiKey.trim()) {
          issues.push(
            t("providerForm.apiKeyRequired", {
              defaultValue: "非官方供应商请填写 API Key",
            }),
          );
        }
      }
    }

    if (hardIssues.length > 0) {
      setSaveErrors([...new Set([...hardIssues, ...issues])]);
      toast.error(hardIssues.join("\n"));
      requestAnimationFrame(() =>
        document.getElementById("provider-save-errors")?.focus(),
      );
      return;
    }

    if (issues.length > 0) {
      // 弹确认框让用户决定是否仍要保存
      setSoftIssues(issues);
      setPendingFormValues(values);
      setPendingLocalProxyRequestOverridesResult(overridesResult);
      return;
    }

    await performSubmit(values, overridesResult);
  };

  const performSubmit = async (
    values: ProviderFormData,
    overridesResult: LocalProxyRequestOverridesBuildResult,
  ) => {
    if (overridesResult.error) {
      toast.error(
        t("providerForm.localProxyRequestOverridesInvalid", {
          defaultValue: `本地代理请求覆盖格式错误：${overridesResult.error}`,
          error: overridesResult.error,
        }),
      );
      return;
    }

    let settingsConfig: string;

    if (appId === "codex") {
      try {
        const shouldStripCodexOfficialAuth =
          isCodexOfficialManagedOauthBound || wasCodexOfficialManagedOauthBound;
        const authJson = shouldStripCodexOfficialAuth
          ? {}
          : JSON.parse(codexAuth);
        const codexConfigForSave = codexConfig ?? "";
        let normalizedCodexConfig =
          category !== "official" && codexConfigForSave.trim()
            ? setCodexWireApi(codexConfigForSave, "responses")
            : codexConfigForSave;
        // 模型映射与「路由接管」解耦：对所有非官方供应商，填了就持久化
        //（Chat 生成兼容路由、原生 Responses 生成 model-catalogs.json），
        // 留空归一化为 [] 即不写。后端只看 modelCatalog.models 是否非空。
        const normalizedCatalogModels =
          category !== "official"
            ? normalizeCodexCatalogModelsForSave(codexCatalogModels)
            : [];
        // The default-model field writes the top-level `model` into the TOML
        // as the user types; only when it was left empty fall back to the
        // first catalog row so "fill mapping only" keeps its old behavior.
        // Stack 布局的 ★ 也是当场写 `model`，这里一样只补空的。
        if (
          normalizedCatalogModels.length > 0 &&
          !extractCodexModelName(normalizedCodexConfig)
        ) {
          normalizedCodexConfig = setCodexModelNameInConfig(
            normalizedCodexConfig,
            normalizedCatalogModels[0].model,
          );
        }
        const configObj = {
          auth: authJson,
          config: normalizedCodexConfig,
        } as {
          auth: unknown;
          config: string;
          modelCatalog?: {
            models: CodexCatalogModel[];
            autoReviewModel?: string;
          };
        };
        if (normalizedCatalogModels.length > 0) {
          configObj.modelCatalog = { models: normalizedCatalogModels };
          // 自动审批模型只能是列表里的（列表里删掉了就不再存，后端也只认列表里的）
          const autoReviewModel = codexAutoReviewModel.trim();
          if (
            autoReviewModel &&
            normalizedCatalogModels.some(
              (model) => model.model === autoReviewModel,
            )
          ) {
            configObj.modelCatalog.autoReviewModel = autoReviewModel;
          }
        }
        settingsConfig = JSON.stringify(configObj);
      } catch (err) {
        settingsConfig = values.settingsConfig.trim();
      }
    } else if (usesGeminiStyleForm(appId)) {
      try {
        const envObj = envStringToObj(geminiEnv);
        const configObj = geminiConfig.trim() ? JSON.parse(geminiConfig) : {};
        const combined: Record<string, unknown> = {
          env: envObj,
          config: configObj,
        };
        // 官方卡没有网关：网关和 Google 登录互斥，不给它留选项
        const effectiveAgyGateway =
          appId === "agy" && category !== "official"
            ? mergeAgyModelsFromLiveConfig(
                agyGateway,
                agyLiveConfig,
                agyModelMetaBackupRef.current ?? undefined,
              )
            : agyGateway;
        const gateway =
          appId === "agy" && category !== "official"
            ? agyGatewayToSettings(effectiveAgyGateway)
            : undefined;
        if (gateway) combined.gateway = gateway;
        // 编辑器显示的 config.json：后端拆出用户改过的全局设置，存行前去掉
        const liveConfig =
          appId === "agy" ? parseAgyLiveConfig(agyLiveConfig) : null;
        if (liveConfig) combined[AGY_LIVE_CONFIG_KEY] = liveConfig;
        settingsConfig = JSON.stringify(combined);
      } catch (err) {
        settingsConfig = values.settingsConfig.trim();
      }
    } else {
      settingsConfig = values.settingsConfig.trim();
    }

    const payload: ProviderFormValues = {
      ...values,
      name: values.name.trim(),
      websiteUrl: values.websiteUrl?.trim() ?? "",
      settingsConfig,
    };

    if (isCodexOfficialProvider) {
      payload.presetCategory = "official";
    }

    if (activePreset) {
      payload.presetId = activePreset.id;
      if (activePreset.category) {
        payload.presetCategory = activePreset.category;
      }
      if (activePreset.isPartner) {
        payload.isPartner = activePreset.isPartner;
      }
    }

    if (!isEditMode && isCodexOfficialManagedOauthBound) {
      const selectedAccountLogin = codexOauthAccounts.find(
        (account) => account.id === selectedCodexAccountId,
      )?.login;
      const presetName = selectedPresetEntry
        ? "nameKey" in selectedPresetEntry.preset &&
          selectedPresetEntry.preset.nameKey
          ? t(selectedPresetEntry.preset.nameKey)
          : selectedPresetEntry.preset.name
        : null;
      if (selectedAccountLogin && presetName && payload.name === presetName) {
        payload.name = `${presetName} (${selectedAccountLogin})`;
      }
    }

    if (!isEditMode && draftCustomEndpoints.length > 0) {
      const customEndpointsToSave: Record<
        string,
        import("@/types").CustomEndpoint
      > = draftCustomEndpoints.reduce(
        (acc, url) => {
          const now = Date.now();
          acc[url] = { url, addedAt: now, lastUsed: undefined };
          return acc;
        },
        {} as Record<string, import("@/types").CustomEndpoint>,
      );

      const hadEndpoints =
        initialData?.meta?.custom_endpoints &&
        Object.keys(initialData.meta.custom_endpoints).length > 0;
      const needsClearEndpoints =
        hadEndpoints && draftCustomEndpoints.length === 0;

      let mergedMeta = needsClearEndpoints
        ? mergeProviderMeta(initialData?.meta, {})
        : mergeProviderMeta(initialData?.meta, customEndpointsToSave);

      if (activePreset?.isPartner) {
        mergedMeta = {
          ...(mergedMeta ?? {}),
          isPartner: true,
        };
      }

      if (activePreset?.partnerPromotionKey) {
        mergedMeta = {
          ...(mergedMeta ?? {}),
          partnerPromotionKey: activePreset.partnerPromotionKey,
        };
      }

      if (mergedMeta !== undefined) {
        payload.meta = mergedMeta;
      }
    }

    const metaSource = payload.meta ?? initialData?.meta;
    const baseMeta: ProviderMeta | undefined = metaSource
      ? { ...metaSource }
      : undefined;
    // Existing-provider edits never own endpoint membership. The backend
    // rejects endpoint-bearing update payloads; add/remove/touch use their
    // dedicated commands and remain safe from stale form snapshots.
    if (isEditMode && baseMeta) {
      delete baseMeta.custom_endpoints;
    }

    const isCopilotProviderForSubmit =
      (appId === "codex" && hasManagedCopilotIdentity) ||
      (appId === "claude" &&
        (hasManagedCopilotIdentity ||
          readSubmitTimeCredentials().baseUrl.includes("githubcopilot.com")));
    const providerType = isCopilotProviderForSubmit
      ? "github_copilot"
      : isClaudeCodexOauthProvider || isCodexOfficialManagedOauthBound
        ? "codex_oauth"
        : undefined;

    // 动过列表才存；清空了存空列表（什么都不发布），和没配（跟着映射）区分开。
    const stackModels =
      appId === "claude" && category !== "official" && claudeStackRows
        ? normalizeClaudeStackModels(claudeStackRows)
        : undefined;

    const nextMeta: ProviderMeta = {
      ...(baseMeta ?? {}),
      // Claude Code、Codex、Antigravity 的通用配置片段已冻结：沿用行里原有的标记，新增时
      // 由后端写 true（兼容旧版）。
      commonConfigEnabled:
        appId === "claude" || appId === "codex" || usesGeminiStyleForm(appId)
          ? initialData?.meta?.commonConfigEnabled
          : undefined,
      endpointAutoSelect,
      claudeDesktopMode: undefined,
      // 保存 providerType（用于识别 Copilot / Codex OAuth 等特殊供应商）
      providerType,
      authBinding: isCopilotProviderForSubmit
        ? {
            source: "managed_account",
            authProvider: "github_copilot",
            accountId: selectedGitHubAccountId ?? undefined,
          }
        : isClaudeCodexOauthProvider
          ? {
              source: "managed_account",
              authProvider: "codex_oauth",
              accountId: selectedCodexAccountId ?? undefined,
            }
          : isCodexOfficialManagedOauthBound
            ? {
                source: "managed_account",
                authProvider: "codex_oauth",
                accountId: selectedCodexAccountId ?? undefined,
              }
            : appId === "agy" && category === "official" && selectedAgyAccountId
              ? {
                  source: "managed_account",
                  authProvider: "agy_oauth",
                  accountId: selectedAgyAccountId,
                }
              : appId === "claude" &&
                  category === "official" &&
                  selectedClaudeAccountId
                ? {
                    source: "managed_account",
                    authProvider: "claude_official",
                    accountId: selectedClaudeAccountId,
                  }
                : undefined,
      // GitHub Copilot 多账号：保存关联的账号 ID
      githubAccountId:
        isCopilotProviderForSubmit && selectedGitHubAccountId
          ? selectedGitHubAccountId
          : undefined,
      codexFastMode: isClaudeCodexOauthProvider ? codexFastMode : undefined,
      codexChatReasoning:
        appId === "codex" && category !== "official" && isCodexChatFormat
          ? normalizeCodexChatReasoningForSave(codexChatReasoning)
          : undefined,
      promptCacheRouting:
        appId === "codex" &&
        category !== "official" &&
        isCodexChatFormat &&
        promptCacheRouting !== "auto"
          ? promptCacheRouting
          : undefined,
      claudeReasoningEffort:
        appId === "claude" &&
        category !== "official" &&
        (localApiFormat === "openai_chat" ||
          localApiFormat === "openai_responses") &&
        claudeReasoningEffort !== "auto"
          ? claudeReasoningEffort
          : undefined,
      customUserAgent:
        (appId === "claude" || appId === "codex") && category !== "official"
          ? customUserAgent.trim() || undefined
          : undefined,
      localProxyRequestOverrides: shouldApplyLocalProxyRequestOverrides
        ? overridesResult.overrides
        : undefined,
      upstreamStreamMode: shouldApplyLocalProxyRequestOverrides
        ? upstreamStreamModeMeta(upstreamStreamMode)
        : undefined,
      apiFormat:
        appId === "claude" && category !== "official"
          ? localApiFormat
          : appId === "codex" && category !== "official" && !isCopilotProvider
            ? localCodexApiFormat
            : undefined,
      codexCopilotApiFormat:
        appId === "codex" &&
        isCopilotProvider &&
        codexCopilotApiFormat !== "auto"
          ? codexCopilotApiFormat
          : undefined,
      apiKeyField:
        appId === "claude" &&
        category !== "official" &&
        localApiKeyField !== "ANTHROPIC_AUTH_TOKEN"
          ? localApiKeyField
          : appId === "codex" &&
              category !== "official" &&
              localCodexApiFormat === "anthropic" &&
              localCodexAnthropicAuthField !== "ANTHROPIC_AUTH_TOKEN"
            ? localCodexAnthropicAuthField
            : undefined,
      // Off by default; persist true only for codex+anthropic when the user explicitly enables it
      impersonateClaudeCode:
        appId === "codex" &&
        category !== "official" &&
        localCodexApiFormat === "anthropic" &&
        localCodexImpersonateClaudeCode
          ? true
          : undefined,
      // Persist only for codex+anthropic when a positive value was entered
      maxOutputTokens:
        appId === "codex" &&
        category !== "official" &&
        localCodexApiFormat === "anthropic" &&
        localCodexMaxOutputTokens.trim() !== "" &&
        Number(localCodexMaxOutputTokens) > 0
          ? Number(localCodexMaxOutputTokens)
          : undefined,
      isFullUrl:
        supportsFullUrl &&
        category !== "official" &&
        !isCopilotProvider &&
        localIsFullUrl
          ? true
          : undefined,
      // 卡片子代理思考强度：仅非官方卡保存，跟随默认时不写。
      claudeSubagentReasoningEffort:
        appId === "claude" &&
        category !== "official" &&
        claudeCardSubagentReasoningEffort
          ? claudeCardSubagentReasoningEffort
          : undefined,
      stackModels,
    };

    // Remove the legacy representative value, including on existing Copilot cards.
    if (appId === "codex" && isCopilotProvider) {
      delete nextMeta.apiFormat;
    }
    if (!isClaudeCodexOauthProvider && "codexFastMode" in nextMeta) {
      delete nextMeta.codexFastMode;
    }
    if (!providerType && "providerType" in nextMeta) {
      delete nextMeta.providerType;
    }
    if (!nextMeta.authBinding && "authBinding" in nextMeta) {
      delete nextMeta.authBinding;
    }
    if (!nextMeta.githubAccountId && "githubAccountId" in nextMeta) {
      delete nextMeta.githubAccountId;
    }

    if (supportsBillingMultiplier) {
      if (billingMultiplier.trim())
        nextMeta.billingMultiplier = billingMultiplier.trim();
      else delete nextMeta.billingMultiplier;
    }
    payload.meta = nextMeta;

    await onSubmit(payload);
  };

  const shouldShowSpeedTest =
    category !== "official" && category !== "cloud_provider";

  const {
    shouldShowApiKeyLink: shouldShowClaudeApiKeyLink,
    websiteUrl: claudeWebsiteUrl,
    isPartner: isClaudePartner,
    partnerPromotionKey: claudePartnerPromotionKey,
  } = useApiKeyLink({
    appId: "claude",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: baseUrl,
  });

  const {
    shouldShowApiKeyLink: shouldShowCodexApiKeyLink,
    websiteUrl: codexWebsiteUrl,
    isPartner: isCodexPartner,
    partnerPromotionKey: codexPartnerPromotionKey,
  } = useApiKeyLink({
    appId: "codex",
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: codexBaseUrl,
  });

  const {
    shouldShowApiKeyLink: shouldShowGeminiApiKeyLink,
    websiteUrl: geminiWebsiteUrl,
    isPartner: isGeminiPartner,
    partnerPromotionKey: geminiPartnerPromotionKey,
  } = useApiKeyLink({
    appId,
    category,
    selectedPresetId,
    presetEntries,
    formWebsiteUrl: form.watch("websiteUrl") || "",
    formBaseUrl: geminiBaseUrl,
  });

  // 使用端点测速候选 hook
  const speedTestEndpoints = useSpeedTestEndpoints({
    appId,
    selectedPresetId,
    presetEntries,
    baseUrl,
    codexBaseUrl,
    initialData,
  });

  const handlePresetChange = (value: string) => {
    setSelectedPresetId(value);
    // Stack 模型是这家自己的：换预设后回到跟着新预设的模型映射。
    setClaudeStackRows(null);
    if (value === "custom") {
      setActivePreset(null);
      form.reset(defaultValues);
      // 自定义卡没有预设来源：协议、认证字段、完整 URL、思考强度与子代理强度全部回到
      // 默认，避免残留上一个预设的设置（尤其 openai_responses 预设会把自定义卡误标成
      // 需要路由的卡）。
      setLocalApiFormat("anthropic");
      setLocalApiKeyField("ANTHROPIC_AUTH_TOKEN");
      setClaudeReasoningEffort("auto");
      setLocalIsFullUrl(false);
      setClaudeCardSubagentReasoningEffort("");

      if (appId === "codex") {
        const template = getCodexCustomTemplate();
        resetCodexConfig(template.auth, template.config);
        setCodexChatReasoning({});
        setPromptCacheRouting("auto");
        setCodexCopilotApiFormat("auto");
        setLocalCodexApiFormat(
          codexApiFormatFromWireApi(extractCodexWireApi(template.config)) ??
            "openai_responses",
        );
        projectCodexDraft(template.auth, template.config);
      }
      if (usesGeminiStyleForm(appId)) {
        const emptyGateway = agyGatewayFromSettings(undefined);
        resetGeminiConfig({}, {});
        agyGatewayRef.current = emptyGateway;
        replaceAgyModelMetaBackup(emptyGateway.models);
        setAgyGateway(emptyGateway);
        projectGeminiDraft({}, {});
      }
      return;
    }

    const entry = presetEntries.find((item) => item.id === value);
    if (!entry) {
      return;
    }

    setActivePreset({
      id: value,
      category: entry.preset.category,
      isPartner: entry.preset.isPartner,
      partnerPromotionKey: entry.preset.partnerPromotionKey,
    });

    if (appId === "codex") {
      const preset = entry.preset as CodexProviderPreset;
      const auth = preset.auth ?? {};
      const config = preset.config ?? "";

      resetCodexConfig(auth, config, preset.modelCatalog ?? []);
      setCodexChatReasoning(preset.codexChatReasoning ?? {});
      setPromptCacheRouting(preset.promptCacheRouting ?? "auto");
      setCodexCopilotApiFormat("auto");
      setLocalCodexApiFormat(
        preset.apiFormat ??
          codexApiFormatFromWireApi(extractCodexWireApi(config)) ??
          "openai_responses",
      );

      form.reset({
        name: preset.nameKey ? t(preset.nameKey) : preset.name,
        websiteUrl: preset.websiteUrl ?? "",
        settingsConfig: JSON.stringify({ auth, config }, null, 2),
        icon: preset.icon ?? "",
        iconColor: preset.iconColor ?? "",
      });
      // Preset selection resets Copilot to auto; do not reuse the previous render's metadata.
      projectCodexDraft(
        auth,
        config,
        preset.category,
        preset.providerType === "github_copilot"
          ? { providerType: preset.providerType }
          : undefined,
      );
      return;
    }

    if (usesGeminiStyleForm(appId)) {
      const preset = entry.preset as GeminiProviderPreset;
      const env = (preset.settingsConfig as any)?.env ?? {};
      const config = (preset.settingsConfig as any)?.config ?? {};

      const presetGateway = agyGatewayFromSettings(preset.settingsConfig);
      resetGeminiConfig(env, config);
      agyGatewayRef.current = presetGateway;
      replaceAgyModelMetaBackup(presetGateway.models);
      setAgyGateway(presetGateway);

      form.reset({
        name: preset.nameKey ? t(preset.nameKey) : preset.name,
        websiteUrl: preset.websiteUrl ?? "",
        settingsConfig: JSON.stringify(preset.settingsConfig, null, 2),
        icon: preset.icon ?? "",
        iconColor: preset.iconColor ?? "",
      });
      projectGeminiDraft(env, config, preset.category);
      return;
    }

    const preset = entry.preset as ProviderPreset;
    const templated = applyTemplateValues(
      preset.settingsConfig,
      preset.templateValues,
    );
    // 预设只带关键字段和独有字段，套在当前 live 上显示（和切换的结果一致）。
    const config =
      appId === "claude"
        ? overlayClaudeProviderFields(
            claudeLiveBase ?? {},
            withClaudeGatewayDefaults(
              templated as Record<string, unknown>,
              preset.category,
            ),
          )
        : templated;

    if (preset.apiFormat) {
      setLocalApiFormat(preset.apiFormat);
    } else {
      setLocalApiFormat("anthropic");
    }
    setClaudeReasoningEffort("auto");

    setLocalApiKeyField(preset.apiKeyField ?? "ANTHROPIC_AUTH_TOKEN");
    setLocalIsFullUrl(preset.isFullUrl ?? false);
    setClaudeCardSubagentReasoningEffort(
      preset.claudeSubagentReasoningEffort ?? "",
    );

    // 预设自带模型清单时，把 modelPicker / modelSettings 写进当前显示中的配置
    // （预设顶层只允许 env，这几项只能由表单生成）。
    // 空列表不算自带清单，仍按模型映射走。
    let settingsConfigJson = JSON.stringify(config, null, 2);
    if (preset.stackModels?.length) {
      const rows = initialClaudeStackRows(preset.stackModels) ?? [];
      setClaudeStackRows(rows);
      settingsConfigJson = syncClaudeConfigFromStackRows(
        settingsConfigJson,
        [],
        rows,
      );
    } else {
      // Stack 模型是这家自己的：换预设后回到跟着新预设的模型映射。
      setClaudeStackRows(null);
    }

    form.reset({
      name: preset.nameKey ? t(preset.nameKey) : preset.name,
      websiteUrl: preset.websiteUrl ?? "",
      settingsConfig: settingsConfigJson,
      icon: preset.icon ?? "",
      iconColor: preset.iconColor ?? "",
    });
  };

  const handleApplyPresetInEdit = (
    entry: SelectorPresetEntry,
    fields: PresetApplyFields,
  ) => {
    const presetDisplayName = entry.preset.nameKey
      ? t(entry.preset.nameKey)
      : entry.preset.name;

    if (appId === "codex") {
      let authObj: Record<string, unknown> = {};
      try {
        authObj = codexAuth.trim() ? JSON.parse(codexAuth) : {};
      } catch {
        authObj = {};
      }
      const merged = mergeCodexPresetDraft(
        {
          name: form.getValues("name"),
          websiteUrl: form.getValues("websiteUrl") ?? "",
          icon: form.getValues("icon") ?? "",
          iconColor: form.getValues("iconColor") ?? "",
          auth: authObj,
          config: codexConfig,
          modelCatalog: codexCatalogModels,
          apiFormat: localCodexApiFormat,
          codexChatReasoning,
          promptCacheRouting,
        },
        entry.preset as CodexProviderPreset,
        fields,
        presetDisplayName,
      );

      resetCodexConfig(merged.auth, merged.config, merged.modelCatalog);
      setCodexChatReasoning(merged.codexChatReasoning);
      setPromptCacheRouting(merged.promptCacheRouting);
      setLocalCodexApiFormat(merged.apiFormat);

      form.setValue("name", merged.name, { shouldDirty: true });
      form.setValue("websiteUrl", merged.websiteUrl, { shouldDirty: true });
      form.setValue("icon", merged.icon, { shouldDirty: true });
      form.setValue("iconColor", merged.iconColor, { shouldDirty: true });
      form.setValue(
        "settingsConfig",
        JSON.stringify({ auth: merged.auth, config: merged.config }, null, 2),
        { shouldDirty: true },
      );
      projectCodexDraft(merged.auth, merged.config);
      toast.success(
        t("providerForm.applyPresetEdit.appliedToast", {
          defaultValue: "已将预设更新到当前草稿，请确认后保存",
        }),
      );
      return;
    }

    if (usesGeminiStyleForm(appId)) {
      let configObj: Record<string, unknown> = {};
      try {
        configObj = geminiConfig.trim() ? JSON.parse(geminiConfig) : {};
      } catch {
        configObj = {};
      }
      const merged = mergeGeminiPresetDraft(
        {
          name: form.getValues("name"),
          websiteUrl: form.getValues("websiteUrl") ?? "",
          icon: form.getValues("icon") ?? "",
          iconColor: form.getValues("iconColor") ?? "",
          env: envStringToObj(geminiEnv),
          config: configObj,
        },
        entry.preset as GeminiProviderPreset,
        fields,
        presetDisplayName,
      );

      resetGeminiConfig(merged.env, merged.config);
      form.setValue("name", merged.name, { shouldDirty: true });
      form.setValue("websiteUrl", merged.websiteUrl, { shouldDirty: true });
      form.setValue("icon", merged.icon, { shouldDirty: true });
      form.setValue("iconColor", merged.iconColor, { shouldDirty: true });
      form.setValue(
        "settingsConfig",
        JSON.stringify({ env: merged.env, config: merged.config }, null, 2),
        { shouldDirty: true },
      );
      projectGeminiDraft(merged.env, merged.config);
      toast.success(
        t("providerForm.applyPresetEdit.appliedToast", {
          defaultValue: "已将预设更新到当前草稿，请确认后保存",
        }),
      );
      return;
    }

    let currentSettingsObj: Record<string, unknown> = {};
    try {
      const raw = form.getValues("settingsConfig");
      currentSettingsObj = raw?.trim() ? JSON.parse(raw) : {};
    } catch {
      currentSettingsObj = {};
    }

    const currentStackModels = claudeStackRows
      ? claudeStackRows
          .map((row) => ({
            model: row.model.trim(),
            displayName: row.displayName?.trim() || undefined,
            oneM: row.oneM || undefined,
            autoCompactWindow: row.autoCompactWindow,
          }))
          .filter((item) => item.model)
      : null;

    const merged = mergeClaudePresetDraft(
      {
        name: form.getValues("name"),
        websiteUrl: form.getValues("websiteUrl") ?? "",
        icon: form.getValues("icon") ?? "",
        iconColor: form.getValues("iconColor") ?? "",
        settingsConfig: currentSettingsObj,
        apiFormat: localApiFormat,
        apiKeyField: localApiKeyField,
        isFullUrl: localIsFullUrl,
        stackModels: currentStackModels,
        claudeReasoningEffort,
        claudeSubagentReasoningEffort: claudeCardSubagentReasoningEffort,
      },
      entry.preset as ProviderPreset,
      fields,
      presetDisplayName,
    );

    setLocalApiFormat(merged.apiFormat);
    setLocalApiKeyField(merged.apiKeyField);
    setLocalIsFullUrl(merged.isFullUrl);
    setClaudeReasoningEffort(merged.claudeReasoningEffort);
    setClaudeCardSubagentReasoningEffort(merged.claudeSubagentReasoningEffort);

    let settingsConfigJson = JSON.stringify(merged.settingsConfig, null, 2);
    if (fields.models) {
      if (merged.stackModels?.length) {
        const rows = initialClaudeStackRows(merged.stackModels) ?? [];
        setClaudeStackRows(rows);
        settingsConfigJson = syncClaudeConfigFromStackRows(
          settingsConfigJson,
          [],
          rows,
        );
      } else {
        setClaudeStackRows(null);
      }
    }

    form.setValue("name", merged.name, { shouldDirty: true });
    form.setValue("websiteUrl", merged.websiteUrl, { shouldDirty: true });
    form.setValue("icon", merged.icon, { shouldDirty: true });
    form.setValue("iconColor", merged.iconColor, { shouldDirty: true });
    form.setValue("settingsConfig", settingsConfigJson, { shouldDirty: true });
    toast.success(
      t("providerForm.applyPresetEdit.appliedToast", {
        defaultValue: "已将预设更新到当前草稿，请确认后保存",
      }),
    );
  };

  const showEditPresetUpdater =
    isEditMode &&
    category !== "official" &&
    initialData?.meta?.authBinding?.source !== "managed_account" &&
    initialData?.meta?.providerType !== "github_copilot" &&
    initialData?.meta?.providerType !== "codex_oauth" &&
    (appId === "claude" || appId === "codex" || usesGeminiStyleForm(appId));

  const settingsConfigErrorField = (
    <FormField
      control={form.control}
      name="settingsConfig"
      render={() => (
        <FormItem className="space-y-0">
          <FormMessage />
        </FormItem>
      )}
    />
  );

  return (
    <>
      <Form {...form}>
        <form
          id="provider-form"
          onSubmit={form.handleSubmit(handleSubmit)}
          className="space-y-6"
        >
          {saveErrors.length > 0 && (
            <div
              id="provider-save-errors"
              role="alert"
              tabIndex={-1}
              className="rounded-control border border-danger p-3 text-danger-text"
            >
              <ul>
                {saveErrors.map((message) => (
                  <li key={message}>{message}</li>
                ))}
              </ul>
            </div>
          )}
          {!initialData ? (
            <ProviderPresetSelector
              selectedPresetId={selectedPresetId}
              presetEntries={presetEntries}
              presetCategoryLabels={presetCategoryLabels}
              onPresetChange={handlePresetChange}
              onUniversalPresetSelect={onUniversalPresetSelect}
              onManageUniversalProviders={onManageUniversalProviders}
              category={category}
            />
          ) : showEditPresetUpdater ? (
            <ApplyPresetToEditDialog
              presetEntries={presetEntries}
              onApply={handleApplyPresetInEdit}
            />
          ) : null}

          <BasicFormFields form={form} />

          {appId === "claude" && (
            <ClaudeFormFields
              providerId={providerId}
              shouldShowApiKey={
                (category !== "cloud_provider" ||
                  hasApiKeyField(form.getValues("settingsConfig"), "claude")) &&
                shouldShowApiKey(form.getValues("settingsConfig"), isEditMode)
              }
              apiKey={apiKey}
              onApiKeyChange={handleApiKeyChange}
              category={category}
              shouldShowApiKeyLink={shouldShowClaudeApiKeyLink}
              websiteUrl={claudeWebsiteUrl}
              isPartner={isClaudePartner}
              partnerPromotionKey={claudePartnerPromotionKey}
              isCopilotPreset={isCopilotProvider}
              isCodexOauthPreset={isClaudeCodexOauthProvider}
              usesOAuth={
                templatePreset?.requiresOAuth === true ||
                isCopilotProvider ||
                isClaudeCodexOauthProvider
              }
              isCopilotAuthenticated={isCopilotAuthenticated}
              selectedGitHubAccountId={selectedGitHubAccountId}
              onGitHubAccountSelect={setSelectedGitHubAccountId}
              onManageAuthAccounts={onManageAuthAccounts}
              isCodexOauthAuthenticated={isCodexOauthAuthenticated}
              selectedCodexAccountId={selectedCodexAccountId}
              onCodexAccountSelect={setSelectedCodexAccountId}
              codexFastMode={codexFastMode}
              onCodexFastModeChange={setCodexFastMode}
              templateValueEntries={templateValueEntries}
              templateValues={templateValues}
              templatePresetName={templatePreset?.name || ""}
              onTemplateValueChange={handleTemplateValueChange}
              shouldShowSpeedTest={shouldShowSpeedTest}
              baseUrl={baseUrl}
              onBaseUrlChange={handleClaudeBaseUrlChange}
              isEndpointModalOpen={isEndpointModalOpen}
              onEndpointModalToggle={setIsEndpointModalOpen}
              onCustomEndpointsChange={
                isEditMode ? undefined : setDraftCustomEndpoints
              }
              autoSelect={endpointAutoSelect}
              onAutoSelectChange={setEndpointAutoSelect}
              showEndpointTools
              shouldShowModelSelector={category !== "official"}
              claudeModel={claudeModel}
              defaultHaikuModel={defaultHaikuModel}
              defaultHaikuModelName={defaultHaikuModelName}
              defaultSonnetModel={defaultSonnetModel}
              defaultSonnetModelName={defaultSonnetModelName}
              defaultOpusModel={defaultOpusModel}
              defaultOpusModelName={defaultOpusModelName}
              defaultFableModel={defaultFableModel}
              defaultFableModelName={defaultFableModelName}
              subagentModel={subagentModel}
              onModelChange={handleModelChange}
              speedTestEndpoints={speedTestEndpoints}
              apiFormat={localApiFormat}
              onApiFormatChange={handleApiFormatChange}
              reasoningEffort={claudeReasoningEffort}
              onReasoningEffortChange={setClaudeReasoningEffort}
              apiKeyField={localApiKeyField}
              onApiKeyFieldChange={handleApiKeyFieldChange}
              isFullUrl={localIsFullUrl}
              onFullUrlChange={setLocalIsFullUrl}
              customUserAgent={customUserAgent}
              onCustomUserAgentChange={setCustomUserAgent}
              billingMultiplier={billingMultiplier}
              onBillingMultiplierChange={
                supportsBillingMultiplier ? setBillingMultiplier : undefined
              }
              localProxyHeadersOverride={localProxyHeadersOverride}
              onLocalProxyHeadersOverrideChange={setLocalProxyHeadersOverride}
              localProxyBodyOverride={localProxyBodyOverride}
              onLocalProxyBodyOverrideChange={setLocalProxyBodyOverride}
              upstreamStreamMode={upstreamStreamMode}
              onUpstreamStreamModeChange={
                shouldApplyLocalProxyRequestOverrides
                  ? setUpstreamStreamMode
                  : undefined
              }
              variant={useStackLayout ? "stack" : "classic"}
              directModeFormatNotice={directModeFormatNotice}
              stackModelRows={shownClaudeStackRows}
              onStackModelRowsChange={handleClaudeStackRowsChange}
              cardSubagentModel={claudeCardSubagentEnv.subagentModel}
              onCardSubagentModelChange={
                category !== "official"
                  ? handleCardSubagentModelChange
                  : undefined
              }
              cardSubagentModelForce={claudeCardSubagentEnv.force}
              onCardSubagentModelForceChange={
                category !== "official"
                  ? handleCardSubagentModelForceChange
                  : undefined
              }
              cardSubagentDisableFork={claudeCardSubagentEnv.disableFork}
              onCardSubagentDisableForkChange={
                category !== "official"
                  ? handleCardSubagentDisableForkChange
                  : undefined
              }
              cardSubagentReasoningEffort={claudeCardSubagentReasoningEffort}
              onCardSubagentReasoningEffortChange={
                category !== "official"
                  ? setClaudeCardSubagentReasoningEffort
                  : undefined
              }
            />
          )}

          {appId === "claude" && category === "official" && (
            <ClaudeAccountSelect
              value={selectedClaudeAccountId}
              onChange={setSelectedClaudeAccountId}
              onManageAccounts={
                onManageAuthAccounts
                  ? () => onManageAuthAccounts("claude_official")
                  : undefined
              }
            />
          )}

          {appId === "codex" && (
            <CodexFormFields
              providerId={providerId}
              isCopilotPreset={isCopilotProvider}
              isCopilotAuthenticated={isCopilotAuthenticated}
              selectedGitHubAccountId={selectedGitHubAccountId}
              onGitHubAccountSelect={setSelectedGitHubAccountId}
              codexApiKey={codexApiKey}
              onApiKeyChange={handleCodexApiKeyChange}
              category={category}
              shouldShowApiKeyLink={shouldShowCodexApiKeyLink}
              websiteUrl={codexWebsiteUrl}
              isPartner={isCodexPartner}
              partnerPromotionKey={codexPartnerPromotionKey}
              isCodexOauthPreset={isCodexOfficialProvider}
              selectedCodexAccountId={selectedCodexAccountId}
              onCodexAccountSelect={setSelectedCodexAccountId}
              onCodexAuthSelectionConfirmed={() =>
                setHasValidCodexOfficialSelection(true)
              }
              onCodexAuthSelectionInvalidated={() =>
                setHasValidCodexOfficialSelection(false)
              }
              onManageAuthAccounts={onManageAuthAccounts}
              codexOauthSelectionLabel={t("codexOauth.signInMethod")}
              codexOauthNoneOptionLabel={t("codexOauth.noneOptionLabel")}
              codexOauthNoneOptionDescription={t(
                "codex.followCodexLoginDescription",
              )}
              codexOauthAllowUnboundSelection
              codexOauthAllowUnboundSelectionWithoutStatus
              codexOauthRequireExplicitSelection={
                requiresExplicitCodexOfficialSelection
              }
              shouldShowSpeedTest={shouldShowSpeedTest}
              codexBaseUrl={codexBaseUrl}
              onBaseUrlChange={handleCodexBaseUrlChange}
              isFullUrl={localIsFullUrl}
              onFullUrlChange={setLocalIsFullUrl}
              isEndpointModalOpen={isCodexEndpointModalOpen}
              onEndpointModalToggle={setIsCodexEndpointModalOpen}
              onCustomEndpointsChange={
                isEditMode ? undefined : setDraftCustomEndpoints
              }
              autoSelect={endpointAutoSelect}
              onAutoSelectChange={setEndpointAutoSelect}
              codexModel={codexModel}
              onModelChange={handleCodexModelChange}
              subagentModel={codexSubagentModel}
              onSubagentModelChange={handleCodexSubagentModelChange}
              subagentReasoningEffort={codexSubagentReasoningEffort}
              onSubagentReasoningEffortChange={
                handleCodexSubagentReasoningEffortChange
              }
              agentMaxThreads={codexAgentMaxThreads}
              multiAgentV2Total={codexMultiAgentV2Total}
              onAgentMaxThreadsChange={handleCodexAgentMaxThreadsChange}
              apiFormat={localCodexApiFormat}
              onApiFormatChange={handleCodexApiFormatChange}
              copilotApiFormat={effectiveCodexCopilotApiFormat}
              onCopilotApiFormatChange={handleCodexCopilotApiFormatChange}
              anthropicAuthField={localCodexAnthropicAuthField}
              onAnthropicAuthFieldChange={setLocalCodexAnthropicAuthField}
              impersonateClaudeCode={localCodexImpersonateClaudeCode}
              onImpersonateClaudeCodeChange={setLocalCodexImpersonateClaudeCode}
              maxOutputTokens={localCodexMaxOutputTokens}
              onMaxOutputTokensChange={setLocalCodexMaxOutputTokens}
              codexChatReasoning={codexChatReasoning}
              onCodexChatReasoningChange={setCodexChatReasoning}
              promptCacheRouting={promptCacheRouting}
              onPromptCacheRoutingChange={setPromptCacheRouting}
              catalogModels={codexCatalogModels}
              onCatalogModelsChange={setCodexCatalogModels}
              autoReviewModel={codexAutoReviewModel}
              onAutoReviewModelChange={setCodexAutoReviewModel}
              speedTestEndpoints={speedTestEndpoints}
              customUserAgent={customUserAgent}
              onCustomUserAgentChange={setCustomUserAgent}
              billingMultiplier={billingMultiplier}
              onBillingMultiplierChange={
                supportsBillingMultiplier ? setBillingMultiplier : undefined
              }
              localProxyHeadersOverride={localProxyHeadersOverride}
              onLocalProxyHeadersOverrideChange={setLocalProxyHeadersOverride}
              localProxyBodyOverride={localProxyBodyOverride}
              onLocalProxyBodyOverrideChange={setLocalProxyBodyOverride}
              upstreamStreamMode={upstreamStreamMode}
              onUpstreamStreamModeChange={
                shouldApplyLocalProxyRequestOverrides
                  ? setUpstreamStreamMode
                  : undefined
              }
              variant={useStackLayout ? "stack" : "classic"}
              directModeFormatNotice={directModeFormatNotice}
            />
          )}

          {usesGeminiStyleForm(appId) && (
            <GeminiFormFields
              appId={appId as "agy"}
              providerId={providerId}
              shouldShowApiKey={shouldShowApiKey(
                form.getValues("settingsConfig"),
                isEditMode,
              )}
              apiKey={geminiApiKey}
              onApiKeyChange={handleGeminiApiKeyChange}
              category={category}
              shouldShowApiKeyLink={shouldShowGeminiApiKeyLink}
              websiteUrl={geminiWebsiteUrl}
              isPartner={isGeminiPartner}
              partnerPromotionKey={geminiPartnerPromotionKey}
              shouldShowSpeedTest={shouldShowSpeedTest}
              baseUrl={geminiBaseUrl}
              onBaseUrlChange={handleGeminiBaseUrlChange}
              isEndpointModalOpen={isEndpointModalOpen}
              onEndpointModalToggle={setIsEndpointModalOpen}
              onCustomEndpointsChange={setDraftCustomEndpoints}
              autoSelect={endpointAutoSelect}
              onAutoSelectChange={setEndpointAutoSelect}
              // Antigravity 第三方卡的模型在网关选项里填模型 ID；这里的是官方卡的显示名
              shouldShowModelField={appId !== "agy" || category === "official"}
              model={geminiModel}
              onModelChange={handleGeminiModelChange}
              speedTestEndpoints={speedTestEndpoints}
            />
          )}

          {appId === "agy" && category !== "official" && (
            <AgyGatewayFields
              value={agyGateway}
              onChange={handleAgyGatewayChange}
              apiKey={geminiApiKey}
              baseUrl={geminiBaseUrl}
              billingMultiplier={billingMultiplier}
              onBillingMultiplierChange={
                supportsBillingMultiplier ? setBillingMultiplier : undefined
              }
            />
          )}

          {/* 切号只实现了 macOS、Windows；别的平台上不显示，卡上已有的绑定原样保留 */}
          {appId === "agy" &&
            category === "official" &&
            canSwitchAgyAccount() && (
              <AgyAccountSelect
                value={selectedAgyAccountId}
                onChange={setSelectedAgyAccountId}
              />
            )}

          {/* 配置编辑器：Codex、Claude、Antigravity 分别使用不同的编辑器 */}
          {useStackLayout ? (
            settingsConfigErrorField
          ) : appId === "codex" ? (
            <>
              <CodexConfigEditorWithName
                control={form.control}
                authValue={codexAuth}
                configValue={codexConfig}
                showRemoteCompaction={category !== "official"}
                isProxyTakeover={isProxyTakeover}
                onAuthChange={setCodexAuth}
                onConfigChange={handleCodexConfigChange}
                authError={codexAuthError}
                configError={codexConfigError}
              />
              {settingsConfigErrorField}
            </>
          ) : appId === "agy" ? (
            category !== "official" || agyLiveConfig.trim() ? (
              <AgyConfigEditor
                value={agyLiveConfig}
                onChange={handleAgyLiveConfigChange}
                error={agyLiveConfigError}
              />
            ) : null
          ) : (
            <>
              <CommonConfigEditor
                value={form.getValues("settingsConfig")}
                onChange={handleSettingsConfigChange}
              />
              {settingsConfigErrorField}
            </>
          )}

          {showButtons && (
            <div className="flex justify-end gap-2">
              <Button variant="outline" type="button" onClick={onCancel}>
                {t("common.cancel")}
              </Button>
              <Button
                type="submit"
                disabled={isSubmitting || isConfirmSubmitting}
              >
                {submitLabel}
              </Button>
            </div>
          )}
        </form>
      </Form>

      <ConfirmDialog
        isOpen={softIssues !== null && softIssues.length > 0}
        variant="info"
        title={t("providerForm.softValidation.title", {
          defaultValue: "配置存在以下问题",
        })}
        message={
          (softIssues ?? []).map((issue) => `• ${issue}`).join("\n") +
          "\n\n" +
          t("providerForm.softValidation.hint", {
            defaultValue:
              "仍要保存吗？保存后切换此供应商时可能失败，可以之后再补全。",
          })
        }
        confirmText={t("providerForm.softValidation.saveAnyway", {
          defaultValue: "仍要保存",
        })}
        cancelText={t("common.cancel")}
        onConfirm={async () => {
          if (isConfirmSubmitting) return;
          const values = pendingFormValues;
          const overridesResult = pendingLocalProxyRequestOverridesResult;
          if (!values || !overridesResult) {
            setSoftIssues(null);
            setPendingFormValues(null);
            setPendingLocalProxyRequestOverridesResult(null);
            return;
          }
          setIsConfirmSubmitting(true);
          try {
            await performSubmit(values, overridesResult);
            setSoftIssues(null);
            setPendingFormValues(null);
            setPendingLocalProxyRequestOverridesResult(null);
          } catch (error) {
            console.error("[ProviderForm] soft-confirm submit failed:", error);
            // 保留确认框和 pending values，让用户可以重试或取消
          } finally {
            setIsConfirmSubmitting(false);
          }
        }}
        onCancel={() => {
          if (isConfirmSubmitting) return;
          setSoftIssues(null);
          setPendingFormValues(null);
          setPendingLocalProxyRequestOverridesResult(null);
        }}
      />
    </>
  );
}

export type ProviderFormValues = ProviderFormData & {
  presetId?: string;
  presetCategory?: ProviderCategory;
  isPartner?: boolean;
  meta?: ProviderMeta;
  providerKey?: string; // Copilot BYOK: user-defined provider key
};
