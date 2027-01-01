import { useCallback, useEffect, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import {
  Collapsible,
  CollapsibleContent,
  CollapsibleTrigger,
} from "@/components/ui/collapsible";
import { toast } from "@/lib/toast";
import { FormLabel } from "@/components/ui/form";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { ChevronDown, ChevronRight } from "lucide-react";
import EndpointSpeedTest from "./EndpointSpeedTest";
import {
  ApiKeySection,
  DirectModeFormatWarning,
  EndpointField,
  FullUrlToggle,
  type DirectModeFormatNotice,
} from "./shared";
import { CopilotAuthSection } from "./CopilotAuthSection";
import { CodexOAuthSection } from "./CodexOAuthSection";
import {
  copilotGetModels,
  copilotGetModelsForAccount,
} from "@/lib/api/copilot";
import type { CopilotModel } from "@/lib/api/copilot";
import { copilotFetchedModels as buildCopilotFetchedModels } from "@/lib/copilot-model-options";
import {
  fetchCodexOauthModels,
  claudeModelFetchApiFormat,
  fetchModelsForConfig,
  modelFetchRequestHeaders,
  showFetchModelsError,
  type FetchedModel,
} from "@/lib/api/model-fetch";
import { CustomUserAgentField } from "./CustomUserAgentField";
import {
  ClaudeStackModelsField,
  type ClaudeStackModelRow,
} from "./ClaudeStackModelsField";
import { ClaudeCardSubagentFields } from "./ClaudeCardSubagentFields";
import { LocalProxyRequestOverridesField } from "./LocalProxyRequestOverridesField";
import {
  UpstreamStreamModeField,
  type UpstreamStreamModeChoice,
} from "./UpstreamStreamModeField";
import { BillingMultiplierField } from "./BillingMultiplierField";
import {
  ClaudeReasoningEffortField,
  type ClaudeReasoningEffortChoice,
} from "./ClaudeReasoningEffortField";
import type {
  ProviderCategory,
  ClaudeApiFormat,
  ClaudeApiKeyField,
} from "@/types";
import type { ManagedAuthProvider } from "@/lib/api";
import type { ClaudeModelEnvField } from "./hooks/useModelState";
import type { TemplateValueConfig } from "@/config/claudeProviderPresets";
import { useEffectiveClaudePresets } from "@/lib/presetRegistry";

interface EndpointCandidate {
  url: string;
}

interface ClaudeFormFieldsProps {
  providerId?: string;
  // API Key
  shouldShowApiKey: boolean;
  apiKey: string;
  onApiKeyChange: (key: string) => void;
  category?: ProviderCategory;
  shouldShowApiKeyLink: boolean;
  websiteUrl: string;
  isPartner?: boolean;
  partnerPromotionKey?: string;

  // GitHub Copilot OAuth
  isCopilotPreset?: boolean;
  usesOAuth?: boolean;
  isCopilotAuthenticated?: boolean;
  /** 当前选中的 GitHub 账号 ID（多账号支持） */
  selectedGitHubAccountId?: string | null;
  /** GitHub 账号选择回调（多账号支持） */
  onGitHubAccountSelect?: (accountId: string | null) => void;
  /** 打开托管账号管理入口 */
  onManageAuthAccounts?: (target: ManagedAuthProvider) => void;

  // Codex OAuth (ChatGPT Plus/Pro)
  isCodexOauthPreset?: boolean;
  isCodexOauthAuthenticated?: boolean;
  selectedCodexAccountId?: string | null;
  onCodexAccountSelect?: (accountId: string | null) => void;
  codexFastMode?: boolean;
  onCodexFastModeChange?: (enabled: boolean) => void;

  // Template Values
  templateValueEntries: Array<[string, TemplateValueConfig]>;
  templateValues: Record<string, TemplateValueConfig>;
  templatePresetName: string;
  onTemplateValueChange: (key: string, value: string) => void;

  // Base URL
  shouldShowSpeedTest: boolean;
  baseUrl: string;
  onBaseUrlChange: (url: string) => void;
  isEndpointModalOpen: boolean;
  onEndpointModalToggle: (open: boolean) => void;
  onCustomEndpointsChange?: (endpoints: string[]) => void;
  autoSelect: boolean;
  onAutoSelectChange: (checked: boolean) => void;
  showEndpointTools?: boolean;

  // Model Selector
  shouldShowModelSelector: boolean;
  claudeModel: string;
  defaultHaikuModel: string;
  defaultHaikuModelName: string;
  defaultSonnetModel: string;
  defaultSonnetModelName: string;
  defaultOpusModel: string;
  defaultOpusModelName: string;
  defaultFableModel: string;
  defaultFableModelName: string;
  subagentModel: string;
  onModelChange: (field: ClaudeModelEnvField, value: string) => void;

  // Speed Test Endpoints
  speedTestEndpoints: EndpointCandidate[];

  // API Format (for Claude-compatible providers that need request/response conversion)
  apiFormat: ClaudeApiFormat;
  onApiFormatChange: (format: ClaudeApiFormat) => void;
  // 转成 OpenAI Chat / Responses 时思考档位的发法
  reasoningEffort: ClaudeReasoningEffortChoice;
  onReasoningEffortChange: (value: ClaudeReasoningEffortChoice) => void;

  // Auth Field (ANTHROPIC_AUTH_TOKEN or ANTHROPIC_API_KEY)
  apiKeyField: ClaudeApiKeyField;
  onApiKeyFieldChange: (field: ClaudeApiKeyField) => void;

  // Full URL mode
  isFullUrl: boolean;
  onFullUrlChange: (value: boolean) => void;

  // Local proxy User-Agent override
  customUserAgent: string;
  onCustomUserAgentChange: (value: string) => void;
  /** 供应商费用倍率；不传 onBillingMultiplierChange 时不显示（官方卡等）。 */
  billingMultiplier?: string;
  onBillingMultiplierChange?: (value: string) => void;
  localProxyHeadersOverride: string;
  onLocalProxyHeadersOverrideChange: (value: string) => void;
  localProxyBodyOverride: string;
  onLocalProxyBodyOverrideChange: (value: string) => void;
  /** 不传则不显示「上游流式」（官方卡等不走这层的场景）。 */
  upstreamStreamMode?: UpstreamStreamModeChoice;
  onUpstreamStreamModeChange?: (value: UpstreamStreamModeChoice) => void;

  /**
   * 布局：`classic` 是直连 / 路由用的完整表单；`stack` 是 Stack 模式的简化面板（连接 +
   * 模型列表 + 高级），不显示模型映射。
   */
  variant?: "classic" | "stack";
  /** 应用实际在直连时传：选了要靠路由转换的格式就在格式下面提示后果。 */
  directModeFormatNotice?: DirectModeFormatNotice;
  /** Stack 布局的模型列表（第一行是这家的默认模型）。 */
  stackModelRows?: ClaudeStackModelRow[];
  onStackModelRowsChange?: (rows: ClaudeStackModelRow[]) => void;

  // 卡片子代理配置区（模型列表下方，classic / stack 共用；官方卡不显示）
  /** `env.CLAUDE_CODE_SUBAGENT_MODEL`，空串 = 跟随主模型。 */
  cardSubagentModel?: string;
  onCardSubagentModelChange?: (value: string) => void;
  /** `env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE === "1"`。 */
  cardSubagentModelForce?: boolean;
  onCardSubagentModelForceChange?: (checked: boolean) => void;
  /** `env.CLAUDE_CODE_FORK_SUBAGENT === "0"`。 */
  cardSubagentDisableFork?: boolean;
  onCardSubagentDisableForkChange?: (checked: boolean) => void;
  /** `meta.claudeSubagentReasoningEffort`，空串 = 跟随默认。 */
  cardSubagentReasoningEffort?: string;
  onCardSubagentReasoningEffortChange?: (value: string) => void;
}

/** 清空列表的 state 更新：已经是空的就原样返回，React 不会因此重渲染 */
function keepEmpty<T>(prev: T[]): T[] {
  return prev.length === 0 ? prev : [];
}

export function ClaudeFormFields({
  providerId,
  shouldShowApiKey,
  apiKey,
  onApiKeyChange,
  category,
  shouldShowApiKeyLink,
  websiteUrl,
  isPartner,
  partnerPromotionKey,
  isCopilotPreset,
  usesOAuth,
  isCopilotAuthenticated,
  selectedGitHubAccountId,
  onGitHubAccountSelect,
  onManageAuthAccounts,
  isCodexOauthPreset,
  isCodexOauthAuthenticated,
  selectedCodexAccountId,
  onCodexAccountSelect,
  codexFastMode,
  onCodexFastModeChange,
  templateValueEntries,
  templateValues,
  templatePresetName,
  onTemplateValueChange,
  shouldShowSpeedTest,
  baseUrl,
  onBaseUrlChange,
  isEndpointModalOpen,
  onEndpointModalToggle,
  onCustomEndpointsChange,
  autoSelect,
  onAutoSelectChange,
  showEndpointTools = true,
  shouldShowModelSelector,
  claudeModel,
  defaultHaikuModel,
  defaultSonnetModel,
  defaultOpusModel,
  defaultFableModel,
  subagentModel,
  speedTestEndpoints,
  apiFormat,
  onApiFormatChange,
  reasoningEffort,
  onReasoningEffortChange,
  apiKeyField,
  onApiKeyFieldChange,
  isFullUrl,
  onFullUrlChange,
  customUserAgent,
  onCustomUserAgentChange,
  billingMultiplier = "",
  onBillingMultiplierChange,
  localProxyHeadersOverride,
  onLocalProxyHeadersOverrideChange,
  localProxyBodyOverride,
  onLocalProxyBodyOverrideChange,
  upstreamStreamMode = "auto",
  onUpstreamStreamModeChange,
  variant = "classic",
  directModeFormatNotice,
  stackModelRows = [],
  onStackModelRowsChange,
  cardSubagentModel = "",
  onCardSubagentModelChange,
  cardSubagentModelForce = false,
  onCardSubagentModelForceChange,
  cardSubagentDisableFork = false,
  onCardSubagentDisableForkChange,
  cardSubagentReasoningEffort = "",
  onCardSubagentReasoningEffortChange,
}: ClaudeFormFieldsProps) {
  const { t } = useTranslation();
  const effectiveClaudePresets = useEffectiveClaudePresets();
  const hasRequestOverrides = Boolean(
    localProxyHeadersOverride.trim() ||
      localProxyBodyOverride.trim() ||
      upstreamStreamMode !== "auto",
  );
  const hasAnyAdvancedValue = !!(
    claudeModel ||
    defaultHaikuModel ||
    defaultSonnetModel ||
    defaultOpusModel ||
    defaultFableModel ||
    subagentModel ||
    (!isCodexOauthPreset && apiFormat !== "anthropic") ||
    reasoningEffort !== "auto" ||
    apiKeyField !== "ANTHROPIC_AUTH_TOKEN" ||
    isFullUrl ||
    customUserAgent ||
    billingMultiplier ||
    hasRequestOverrides
  );
  const [advancedExpanded, setAdvancedExpanded] = useState(hasAnyAdvancedValue);

  // 预设填充高级值后自动展开（仅从折叠→展开，不会自动折叠）
  useEffect(() => {
    if (hasAnyAdvancedValue) {
      setAdvancedExpanded(true);
    }
  }, [hasAnyAdvancedValue]);

  // Stack 布局的高级区只有完整 URL、User-Agent 和请求覆盖，开了或填了才展开。
  const [stackAdvancedExpanded, setStackAdvancedExpanded] = useState(
    isFullUrl ||
      !!customUserAgent ||
      !!billingMultiplier ||
      hasRequestOverrides,
  );

  // Copilot 可用模型列表
  const [copilotModels, setCopilotModels] = useState<CopilotModel[]>([]);
  const [copilotAutoRoutingSupported, setCopilotAutoRoutingSupported] =
    useState(false);
  const [modelsLoading, setModelsLoading] = useState(false);
  const copilotModelsRequestRef = useRef(0);

  // Codex OAuth 可用模型列表
  const [codexOauthModels, setCodexOauthModels] = useState<FetchedModel[]>([]);
  const [codexOauthModelsLoading, setCodexOauthModelsLoading] = useState(false);
  const codexOauthModelsRequestRef = useRef(0);
  // 通用模型获取（非 Copilot 供应商）
  const [fetchedModels, setFetchedModels] = useState<FetchedModel[]>([]);
  const [isFetchingModels, setIsFetchingModels] = useState(false);

  // 多模型列表拉取成功后直接打开选择弹窗，不再提示成功。
  const opensModelPicker = !!onStackModelRowsChange;
  const showModelFetchResult = useCallback(
    (count: number) => {
      if (count === 0) {
        toast.info(t("providerForm.fetchModelsEmpty"));
      } else if (!opensModelPicker) {
        toast.success(t("providerForm.fetchModelsSuccess", { count }));
      }
    },
    [opensModelPicker, t],
  );

  const handleFetchModels = useCallback(() => {
    if (!baseUrl || !apiKey) {
      showFetchModelsError(null, t, {
        hasApiKey: !!apiKey,
        hasBaseUrl: !!baseUrl,
      });
      return;
    }
    // 当 baseURL 仍是某预设的默认值时，优先使用预设上的 modelsUrl 覆写
    // 避免多走一次失败的候选请求（如 DeepSeek 把 /models 挂在根，而不是 /anthropic 子路径下）
    const matchedPreset = effectiveClaudePresets.find((p) => {
      const env = (p.settingsConfig as { env?: Record<string, string> })?.env;
      return env?.ANTHROPIC_BASE_URL === baseUrl;
    });
    const modelsUrl = matchedPreset?.modelsUrl;

    setIsFetchingModels(true);
    fetchModelsForConfig(
      baseUrl,
      apiKey,
      isFullUrl,
      modelsUrl,
      customUserAgent,
      {
        apiFormat: claudeModelFetchApiFormat(apiFormat, apiKeyField),
        requestHeaders: modelFetchRequestHeaders(localProxyHeadersOverride),
      },
    )
      .then((models) => {
        setFetchedModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        console.warn("[ModelFetch] Failed:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => setIsFetchingModels(false));
  }, [
    baseUrl,
    apiKey,
    isFullUrl,
    customUserAgent,
    apiFormat,
    apiKeyField,
    localProxyHeadersOverride,
    effectiveClaudePresets,
    showModelFetchResult,
    t,
  ]);

  const handleFetchCopilotModels = useCallback(() => {
    if (!isCopilotAuthenticated) {
      toast.error(
        t("copilot.loginRequired", {
          defaultValue: "请先登录 GitHub Copilot",
        }),
      );
      return;
    }

    const requestId = copilotModelsRequestRef.current + 1;
    copilotModelsRequestRef.current = requestId;
    setModelsLoading(true);
    const fetchModels = selectedGitHubAccountId
      ? copilotGetModelsForAccount(selectedGitHubAccountId)
      : copilotGetModels();

    fetchModels
      .then((options) => {
        if (copilotModelsRequestRef.current !== requestId) return;
        const models = options.models;
        setCopilotModels(models);
        setCopilotAutoRoutingSupported(options.autoRoutingSupported);
        if (models.length === 0 && !options.autoRoutingSupported) {
          // Copilot Free 账号的模型都不允许在模型选择器中使用，会被后端过滤成空
          toast.info(t("copilot.noPickerModelsClaude"));
        } else {
          showModelFetchResult(
            models.length + Number(options.autoRoutingSupported),
          );
        }
      })
      .catch((err) => {
        if (copilotModelsRequestRef.current !== requestId) return;
        console.warn("[Copilot] Failed to fetch models:", err);
        toast.error(
          t("copilot.loadModelsFailed", {
            defaultValue: "加载 Copilot 模型列表失败",
          }),
        );
      })
      .finally(() => {
        if (copilotModelsRequestRef.current === requestId) {
          setModelsLoading(false);
        }
      });
  }, [
    isCopilotAuthenticated,
    selectedGitHubAccountId,
    showModelFetchResult,
    t,
  ]);

  const handleFetchCodexOauthModels = useCallback(() => {
    if (!isCodexOauthAuthenticated) {
      toast.error(
        t("codexOauth.loginRequired", {
          defaultValue: "请先登录 ChatGPT 账号",
        }),
      );
      return;
    }

    const requestId = codexOauthModelsRequestRef.current + 1;
    codexOauthModelsRequestRef.current = requestId;
    setCodexOauthModelsLoading(true);
    fetchCodexOauthModels(selectedCodexAccountId)
      .then((models) => {
        if (codexOauthModelsRequestRef.current !== requestId) return;
        setCodexOauthModels(models);
        showModelFetchResult(models.length);
      })
      .catch((err) => {
        if (codexOauthModelsRequestRef.current !== requestId) return;
        console.warn("[CodexOAuth] Failed to fetch models:", err);
        showFetchModelsError(err, t);
      })
      .finally(() => {
        if (codexOauthModelsRequestRef.current === requestId) {
          setCodexOauthModelsLoading(false);
        }
      });
  }, [
    isCodexOauthAuthenticated,
    selectedCodexAccountId,
    showModelFetchResult,
    t,
  ]);

  useEffect(() => {
    codexOauthModelsRequestRef.current += 1;
    setCodexOauthModels(keepEmpty);
    setCodexOauthModelsLoading(false);
  }, [isCodexOauthPreset, isCodexOauthAuthenticated, selectedCodexAccountId]);

  const modelFetchLoading = isCopilotPreset
    ? modelsLoading
    : isCodexOauthPreset
      ? codexOauthModelsLoading
      : isFetchingModels;
  const handleModelFetchClick = isCopilotPreset
    ? handleFetchCopilotModels
    : isCodexOauthPreset
      ? handleFetchCodexOauthModels
      : handleFetchModels;

  // The response carries account-wide Auto separately from picker-visible model metadata.
  const copilotFetchedModels: FetchedModel[] = isCopilotPreset
    ? buildCopilotFetchedModels(
        {
          models: copilotModels,
          autoRoutingSupported: copilotAutoRoutingSupported,
        },
        t("copilot.autoModelName", { defaultValue: "GitHub Copilot Auto" }),
      )
    : [];

  const oauthSections = (
    <>
      {/* GitHub Copilot OAuth 认证 */}
      {isCopilotPreset && (
        <CopilotAuthSection
          mode="select"
          selectedAccountId={selectedGitHubAccountId}
          onAccountSelect={onGitHubAccountSelect}
          onManageAccounts={
            onManageAuthAccounts
              ? () => onManageAuthAccounts("github_copilot")
              : undefined
          }
        />
      )}

      {/* Codex OAuth 认证 (ChatGPT Plus/Pro) */}
      {isCodexOauthPreset && (
        <CodexOAuthSection
          mode="select"
          selectedAccountId={selectedCodexAccountId}
          onAccountSelect={onCodexAccountSelect}
          onManageAccounts={
            onManageAuthAccounts
              ? () => onManageAuthAccounts("codex_oauth")
              : undefined
          }
          fastModeEnabled={codexFastMode}
          onFastModeChange={onCodexFastModeChange}
        />
      )}
    </>
  );

  const apiKeySection = (
    <>
      {/* API Key 输入框（非 OAuth 预设时显示） */}
      {shouldShowApiKey && !usesOAuth && (
        <ApiKeySection
          value={apiKey}
          onChange={onApiKeyChange}
          category={category}
          required
          shouldShowLink={shouldShowApiKeyLink}
          websiteUrl={websiteUrl}
          isPartner={isPartner}
          partnerPromotionKey={partnerPromotionKey}
        />
      )}
    </>
  );

  const templateSection = (
    <>
      {/* 模板变量输入 */}
      {templateValueEntries.length > 0 && (
        <div className="space-y-3">
          <FormLabel>
            {t("providerForm.parameterConfig", {
              name: templatePresetName,
              defaultValue: `${templatePresetName} 参数配置`,
            })}
          </FormLabel>
          <div className="space-y-4">
            {templateValueEntries.map(([key, config]) => (
              <div key={key} className="space-y-2">
                <FormLabel htmlFor={`template-${key}`}>
                  {config.label}
                </FormLabel>
                <ImeSafeInput
                  id={`template-${key}`}
                  type="text"
                  required
                  value={
                    templateValues[key]?.editorValue ??
                    config.editorValue ??
                    config.defaultValue ??
                    ""
                  }
                  onValueChange={(next) => onTemplateValueChange(key, next)}
                  placeholder={config.placeholder || config.label}
                  autoComplete="off"
                />
              </div>
            ))}
          </div>
        </div>
      )}
    </>
  );

  // 字段说明一律收进字段名后的「?」（和 Codex 表单一致），页面上只留后果提示。
  const endpointHint =
    apiFormat === "openai_responses"
      ? t("providerForm.apiHintResponses")
      : apiFormat === "openai_chat"
        ? t("providerForm.apiHintOAI")
        : apiFormat === "gemini_native"
          ? t("providerForm.apiHintGeminiNative")
          : t("providerForm.apiHint");

  const endpointSection = (
    <>
      {/* Base URL 输入框；Codex 托管账号卡的上游地址由后端固定，不显示 */}
      {shouldShowSpeedTest && !isCodexOauthPreset && (
        <EndpointField
          id="baseUrl"
          label={t("providerForm.apiEndpoint")}
          value={baseUrl}
          onChange={onBaseUrlChange}
          placeholder={t("providerForm.apiEndpointPlaceholder")}
          help={endpointHint}
          showManageButton={showEndpointTools}
          onManageClick={
            showEndpointTools ? () => onEndpointModalToggle(true) : undefined
          }
        />
      )}
    </>
  );

  const speedTestModal = (
    <>
      {/* 端点测速弹窗 */}
      {shouldShowSpeedTest && showEndpointTools && isEndpointModalOpen && (
        <EndpointSpeedTest
          appId="claude"
          providerId={providerId}
          value={baseUrl}
          onChange={onBaseUrlChange}
          initialEndpoints={speedTestEndpoints}
          visible={isEndpointModalOpen}
          onClose={() => onEndpointModalToggle(false)}
          autoSelect={autoSelect}
          onAutoSelectChange={onAutoSelectChange}
          onCustomEndpointsChange={onCustomEndpointsChange}
        />
      )}
    </>
  );

  const copilotRoutingNotice = isCopilotPreset && (
    <p className="text-xs leading-relaxed text-fg-2">
      {t("copilot.automaticFormatHint")}
    </p>
  );

  // 上游格式、认证字段：经典布局放在高级选项里，Stack 布局放在连接区。
  const apiFormatLabel = t("providerForm.apiFormat", {
    defaultValue: "上游格式",
  });

  const apiFormatField = (
    <>
      {/* 上游格式选择（仅非云服务商显示；Codex 托管账号卡的格式由后端固定） */}
      {category !== "cloud_provider" && !isCodexOauthPreset && (
        <div className="space-y-2">
          <div className="flex items-center gap-0.5">
            <FormLabel htmlFor="apiFormat">{apiFormatLabel}</FormLabel>
            <HelpTip title={apiFormatLabel}>
              {t("providerForm.apiFormatHelp", {
                defaultValue:
                  "看供应商原生支持哪种协议：Anthropic Messages 原样转发、不转换格式；其余三种由路由转成 Anthropic Messages。",
              })}
            </HelpTip>
          </div>
          <Select
            value={apiFormat}
            onValueChange={onApiFormatChange}
            disabled={isCopilotPreset}
          >
            <SelectTrigger id="apiFormat" className="w-full">
              <SelectValue>
                {isCopilotPreset ? t("copilot.automaticFormat") : undefined}
              </SelectValue>
            </SelectTrigger>
            <SelectContent>
              <SelectItem value="anthropic">
                {t("providerForm.apiFormatAnthropic", {
                  defaultValue: "Anthropic Messages (原生)",
                })}
              </SelectItem>
              <SelectItem value="openai_chat">
                {t("providerForm.apiFormatOpenAIChat", {
                  defaultValue: "OpenAI Chat Completions (需转换)",
                })}
              </SelectItem>
              <SelectItem value="openai_responses">
                {t("providerForm.apiFormatOpenAIResponses", {
                  defaultValue: "OpenAI Responses API (需转换)",
                })}
              </SelectItem>
              <SelectItem value="gemini_native">
                {t("providerForm.apiFormatGeminiNative", {
                  defaultValue: "Gemini Native generateContent (需转换)",
                })}
              </SelectItem>
            </SelectContent>
          </Select>
          {directModeFormatNotice && apiFormat !== "anthropic" && (
            <DirectModeFormatWarning notice={directModeFormatNotice} />
          )}
        </div>
      )}
      {category !== "cloud_provider" &&
        !isCodexOauthPreset &&
        !isCopilotPreset &&
        (apiFormat === "openai_chat" || apiFormat === "openai_responses") && (
          <ClaudeReasoningEffortField
            id="claudeReasoningEffort"
            value={reasoningEffort}
            onChange={onReasoningEffortChange}
          />
        )}
    </>
  );

  // 认证字段选择器
  const authFieldLabel = t("providerForm.authField", {
    defaultValue: "认证字段",
  });
  const authFieldSelect = (
    <div className="space-y-2">
      <div className="flex items-center gap-0.5">
        <FormLabel>{authFieldLabel}</FormLabel>
        <HelpTip title={authFieldLabel}>
          {t("providerForm.authFieldHint", {
            defaultValue:
              "直连时是写进 settings.json 的变量名；经过路由时，AUTH_TOKEN 以 Bearer、API_KEY 以 x-api-key 发给上游。",
          })}
        </HelpTip>
      </div>
      <Select
        value={apiKeyField}
        onValueChange={(v) => onApiKeyFieldChange(v as ClaudeApiKeyField)}
      >
        <SelectTrigger aria-label={authFieldLabel}>
          <SelectValue />
        </SelectTrigger>
        <SelectContent>
          <SelectItem value="ANTHROPIC_AUTH_TOKEN">
            {t("providerForm.authFieldAuthToken", {
              defaultValue: "ANTHROPIC_AUTH_TOKEN（默认）",
            })}
          </SelectItem>
          <SelectItem value="ANTHROPIC_API_KEY">
            {t("providerForm.authFieldApiKey", {
              defaultValue: "ANTHROPIC_API_KEY",
            })}
          </SelectItem>
        </SelectContent>
      </Select>
    </div>
  );

  // 完整 URL 跟着地址框：托管账号卡的地址由后端固定，没有这个开关。
  const fullUrlToggle = shouldShowSpeedTest &&
    showEndpointTools &&
    !isCodexOauthPreset && (
      <FullUrlToggle
        checked={isFullUrl}
        onCheckedChange={onFullUrlChange}
        geminiNative={apiFormat === "gemini_native"}
      />
    );

  // 这一组都只在路由、聚合模式下生效：在分组开头说一次，各自的作用收进字段名后的「?」。
  const userAgentAndOverrides = (
    <>
      <p className="text-xs leading-relaxed text-fg-2">
        {t("codexConfig.routeOnlySettingsHint", {
          defaultValue: "以下设置只在路由、聚合模式下生效。",
        })}
      </p>
      {onBillingMultiplierChange && (
        <BillingMultiplierField
          id="claude-billing-multiplier"
          value={billingMultiplier}
          onChange={onBillingMultiplierChange}
        />
      )}
      <CustomUserAgentField
        id="claude-custom-user-agent"
        value={customUserAgent}
        onChange={onCustomUserAgentChange}
        help={t("providerForm.customUserAgentHelp", {
          defaultValue: "替换转发到供应商的请求里的 User-Agent。",
        })}
      />
      <div className="space-y-3 border-t border-border pt-3">
        {onUpstreamStreamModeChange && (
          <UpstreamStreamModeField
            id="claude-upstream-stream-mode"
            value={upstreamStreamMode}
            onChange={onUpstreamStreamModeChange}
          />
        )}
        <LocalProxyRequestOverridesField
          headersJson={localProxyHeadersOverride}
          bodyJson={localProxyBodyOverride}
          onHeadersJsonChange={onLocalProxyHeadersOverrideChange}
          onBodyJsonChange={onLocalProxyBodyOverrideChange}
          help={t("providerForm.localProxyRequestOverridesHelp", {
            defaultValue: "作用于格式转换后发给上游的请求。",
          })}
        />
      </div>
    </>
  );

  // 卡片子代理配置区：classic / stack 共用，仅非官方卡显示；模型选项取当前模型列表。
  const showCardSubagent = !!onCardSubagentModelChange;
  const cardSubagentSection = showCardSubagent && (
    <ClaudeCardSubagentFields
      rows={stackModelRows}
      subagentModel={cardSubagentModel}
      onSubagentModelChange={(value) => onCardSubagentModelChange?.(value)}
      forceSubagentModel={cardSubagentModelForce}
      onForceSubagentModelChange={(checked) =>
        onCardSubagentModelForceChange?.(checked)
      }
      disableForkSubagent={cardSubagentDisableFork}
      onDisableForkSubagentChange={(checked) =>
        onCardSubagentDisableForkChange?.(checked)
      }
      reasoningEffort={cardSubagentReasoningEffort}
      onReasoningEffortChange={(value) =>
        onCardSubagentReasoningEffortChange?.(value)
      }
    />
  );

  if (variant === "stack") {
    // 批量勾选模型用当前预设对应的那份上游列表。
    const stackFetchedModels: FetchedModel[] = isCopilotPreset
      ? copilotFetchedModels
      : isCodexOauthPreset
        ? codexOauthModels
        : fetchedModels;
    // 认证字段只对 Anthropic 格式、自己填 Key 的供应商有意义，放在 Key 旁边。
    const showAuthField =
      shouldShowApiKey &&
      !usesOAuth &&
      !isCodexOauthPreset &&
      apiFormat === "anthropic";

    return (
      <>
        {oauthSections}
        {copilotRoutingNotice}
        {apiFormatField}
        {apiKeySection}
        {showAuthField && authFieldSelect}
        {templateSection}
        {endpointSection}
        {speedTestModal}

        {onStackModelRowsChange && (
          <ClaudeStackModelsField
            rows={stackModelRows}
            onRowsChange={onStackModelRowsChange}
            fetchedModels={stackFetchedModels}
            onFetchModels={handleModelFetchClick}
            isFetchingModels={modelFetchLoading}
            baseUrl={baseUrl}
            getProbeConfig={
              !isCopilotPreset && !isCodexOauthPreset
                ? () => ({
                    baseUrl,
                    apiKey,
                    appType: "claude",
                    apiFormat,
                    isFullUrl,
                    apiKeyField,
                    customUserAgent,
                    requestHeaders: modelFetchRequestHeaders(
                      localProxyHeadersOverride,
                    ),
                  })
                : undefined
            }
          />
        )}

        {cardSubagentSection}

        {/* 高级区只有 UA 和请求覆盖；Copilot 的转发会跳过这两项，整块不显示 */}
        {!isCopilotPreset && (
          <Collapsible
            open={stackAdvancedExpanded}
            onOpenChange={setStackAdvancedExpanded}
            className="rounded-lg border border-border p-4"
          >
            <CollapsibleTrigger asChild>
              <Button
                type="button"
                variant={null}
                size="sm"
                className="h-8 w-full justify-start gap-1.5 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
              >
                {stackAdvancedExpanded ? (
                  <ChevronDown className="h-4 w-4" />
                ) : (
                  <ChevronRight className="h-4 w-4" />
                )}
                {t("providerForm.advancedOptionsToggle")}
              </Button>
            </CollapsibleTrigger>
            <CollapsibleContent className="space-y-4 pt-2">
              {fullUrlToggle && (
                <div className="border-b border-border pb-3">
                  {fullUrlToggle}
                </div>
              )}
              {userAgentAndOverrides}
            </CollapsibleContent>
          </Collapsible>
        )}
      </>
    );
  }

  return (
    <>
      {oauthSections}
      {copilotRoutingNotice}
      {apiKeySection}
      {templateSection}
      {endpointSection}
      {speedTestModal}

      {shouldShowModelSelector && (
        <Collapsible
          open={advancedExpanded}
          onOpenChange={setAdvancedExpanded}
          className="rounded-lg border border-border p-4"
        >
          <CollapsibleTrigger asChild>
            <Button
              type="button"
              variant={null}
              size="sm"
              className="h-8 w-full justify-start gap-1.5 px-0 text-sm font-medium text-fg-1 hover:opacity-70 active:scale-100"
            >
              {advancedExpanded ? (
                <ChevronDown className="h-4 w-4" />
              ) : (
                <ChevronRight className="h-4 w-4" />
              )}
              {t("providerForm.advancedOptionsToggle")}
            </Button>
          </CollapsibleTrigger>
          <CollapsibleContent className="space-y-4 pt-2">
            {apiFormatField}

            {fullUrlToggle}

            {/* 认证字段只决定 Anthropic 格式上游的认证头（OpenAI 格式一律 Bearer）；Copilot
                靠它决定占位符写在哪个变量；Codex 托管账号卡的认证由后端注入。 */}
            {!isCodexOauthPreset &&
              (apiFormat === "anthropic" || isCopilotPreset) &&
              authFieldSelect}

            {/* 多模型列表（modelPicker + modelSettings） */}
            {onStackModelRowsChange && (
              <div className="border-t border-border pt-4">
                <ClaudeStackModelsField
                  rows={stackModelRows}
                  onRowsChange={onStackModelRowsChange}
                  fetchedModels={
                    isCopilotPreset
                      ? copilotFetchedModels
                      : isCodexOauthPreset
                        ? codexOauthModels
                        : fetchedModels
                  }
                  onFetchModels={handleModelFetchClick}
                  isFetchingModels={modelFetchLoading}
                  baseUrl={baseUrl}
                  getProbeConfig={
                    !isCopilotPreset && !isCodexOauthPreset
                      ? () => ({
                          baseUrl,
                          apiKey,
                          appType: "claude",
                          apiFormat,
                          isFullUrl,
                          apiKeyField,
                          customUserAgent,
                          requestHeaders: modelFetchRequestHeaders(
                            localProxyHeadersOverride,
                          ),
                        })
                      : undefined
                  }
                />
              </div>
            )}

            {/* 卡片子代理配置区（与 stack 布局共用的同一片段） */}
            {cardSubagentSection}

            {/* Copilot 的请求由转发层按 Copilot 客户端的样子发，UA 和请求覆盖都会被跳过 */}
            {!isCopilotPreset && (
              <div className="space-y-4 border-t border-border pt-4">
                {userAgentAndOverrides}
              </div>
            )}
          </CollapsibleContent>
        </Collapsible>
      )}
    </>
  );
}
