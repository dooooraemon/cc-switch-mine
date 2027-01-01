import { useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  CheckCircle2,
  FlaskConical,
  Loader2,
  Plus,
  XCircle,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { Input } from "@/components/ui/input";
import { CHECKBOX_CLASS, V7Dialog } from "@/components/mcp/formBits";
import { useCommonProbeModelGroups } from "@/config/commonProbeModels";
import {
  probeModelsForConfig,
  type ModelProbeResult,
} from "@/lib/api/model-probe";
import type { AppId } from "@/lib/api/types";
import { toast } from "@/lib/toast";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";

export interface ProbeConfigSnapshot {
  baseUrl: string;
  apiKey: string;
  appType?: AppId;
  impersonateClaudeCode?: boolean;
  apiFormat?: string;
  isFullUrl?: boolean;
  apiKeyField?: string;
  customUserAgent?: string;
  requestHeaders?: Record<string, string>;
}

interface ProbeModelsPickerProps {
  /** 从当前表单读取最新探测配置；返回 null 或缺少必要字段时弹窗不会打开并弹出提示 */
  getProbeConfig: () => ProbeConfigSnapshot;
  /** 卡片中已配置的模型 ID（用于标记已添加 & 避免重复选中） */
  configuredModelIds: string[];
  /** 将用户勾选的可用模型添加到卡片模型列表 */
  onAddModels: (models: string[]) => void;
  disabled?: boolean;
}

const MAX_PROBE_COUNT = 50;

export function ProbeModelsPicker({
  getProbeConfig,
  configuredModelIds,
  onAddModels,
  disabled,
}: ProbeModelsPickerProps) {
  const { t } = useTranslation();
  const [open, setOpen] = useState(false);

  const handleOpen = () => {
    const cfg = getProbeConfig();
    const hasBaseUrl = cfg.baseUrl.trim().length > 0;
    const hasApiKey = cfg.apiKey.trim().length > 0;
    const hasHeaders =
      cfg.requestHeaders != null && Object.keys(cfg.requestHeaders).length > 0;

    if (!hasBaseUrl && !hasApiKey && !hasHeaders) {
      toast.error(t("providerForm.fetchModelsNeedConfig"));
      return;
    }
    if (!hasBaseUrl) {
      toast.error(t("providerForm.fetchModelsNeedEndpoint"));
      return;
    }
    if (!hasApiKey && !hasHeaders) {
      toast.error(t("providerForm.fetchModelsNeedApiKey"));
      return;
    }
    setOpen(true);
  };

  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        onClick={handleOpen}
        disabled={disabled}
        className="h-7 gap-1"
      >
        <FlaskConical className="h-3.5 w-3.5" />
        {t("providerForm.probeModels.button", {
          defaultValue: "测试可用模型",
        })}
      </Button>

      <V7Dialog open={open} width={640} onOpenChange={setOpen}>
        <ProbeModelsPickerBody
          getProbeConfig={getProbeConfig}
          configuredModelIds={configuredModelIds}
          onAddModels={(models) => {
            onAddModels(models);
            setOpen(false);
          }}
          onCancel={() => setOpen(false)}
        />
      </V7Dialog>
    </>
  );
}

function ProbeModelsPickerBody({
  getProbeConfig,
  configuredModelIds,
  onAddModels,
  onCancel,
}: {
  getProbeConfig: () => ProbeConfigSnapshot;
  configuredModelIds: string[];
  onAddModels: (models: string[]) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const groups = useCommonProbeModelGroups();
  const configuredSet = useMemo(
    () => new Set(configuredModelIds.map((id) => id.trim()).filter(Boolean)),
    [configuredModelIds],
  );

  const [customModels, setCustomModels] = useState<string[]>([]);
  const [customInput, setCustomInput] = useState("");
  const [probeSelected, setProbeSelected] = useState<Set<string>>(new Set());
  const [applySelected, setApplySelected] = useState<Set<string>>(new Set());
  const [results, setResults] = useState<Record<string, ModelProbeResult>>({});
  const [isProbing, setIsProbing] = useState(false);
  const [probeError, setProbeError] = useState<string | null>(null);

  const mountedRef = useRef(true);
  const seqRef = useRef(0);

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      seqRef.current += 1;
    };
  }, []);

  const allGroups = useMemo(() => {
    if (customModels.length === 0) return groups;
    return [
      ...groups,
      {
        vendor: "custom" as const,
        label: t("providerForm.probeModels.customGroup", {
          defaultValue: "自定义模型",
        }),
        models: customModels,
      },
    ];
  }, [groups, customModels, t]);

  const toggleProbeModel = (model: string) => {
    setProbeSelected((prev) => {
      const next = new Set(prev);
      if (next.has(model)) next.delete(model);
      else next.add(model);
      return next;
    });
  };

  const toggleGroup = (models: string[]) => {
    const allChecked =
      models.length > 0 && models.every((m) => probeSelected.has(m));
    setProbeSelected((prev) => {
      const next = new Set(prev);
      if (allChecked) {
        for (const m of models) next.delete(m);
      } else {
        for (const m of models) next.add(m);
      }
      return next;
    });
  };

  const handleAddCustom = () => {
    const parsed = customInput
      .split(/[\n,，]+/)
      .map((item) => item.trim())
      .filter(Boolean);
    if (parsed.length === 0) return;

    const known = new Set([
      ...groups.flatMap((g) => g.models),
      ...customModels,
    ]);
    const additions = parsed.filter((m) => !known.has(m));
    if (additions.length > 0) {
      setCustomModels((prev) => [...prev, ...additions]);
    }
    setProbeSelected((prev) => {
      const next = new Set(prev);
      for (const m of parsed) next.add(m);
      return next;
    });
    setCustomInput("");
  };

  const handleRunProbe = async () => {
    const targets = Array.from(probeSelected);
    if (targets.length === 0) {
      toast.info(
        t("providerForm.probeModels.selectFirst", {
          defaultValue: "请先勾选要测试的模型",
        }),
      );
      return;
    }
    if (targets.length > MAX_PROBE_COUNT) {
      toast.error(
        t("providerForm.probeModels.tooMany", {
          max: MAX_PROBE_COUNT,
          defaultValue: `单次最多测试 ${MAX_PROBE_COUNT} 个模型`,
        }),
      );
      return;
    }

    const cfg = getProbeConfig();
    const seq = ++seqRef.current;
    setIsProbing(true);
    setProbeError(null);

    try {
      const list = await probeModelsForConfig({
        baseUrl: cfg.baseUrl,
        apiKey: cfg.apiKey,
        models: targets,
        appType: cfg.appType,
        impersonateClaudeCode: cfg.impersonateClaudeCode,
        apiFormat: cfg.apiFormat,
        isFullUrl: cfg.isFullUrl,
        apiKeyField: cfg.apiKeyField,
        customUserAgent: cfg.customUserAgent,
        requestHeaders: cfg.requestHeaders,
      });
      if (!mountedRef.current || seq !== seqRef.current) return;

      setResults((prev) => {
        const next = { ...prev };
        for (const item of list) {
          next[item.model] = item;
        }
        return next;
      });
      setApplySelected((prev) => {
        const next = new Set(prev);
        for (const item of list) {
          if (item.success && !configuredSet.has(item.model)) {
            next.add(item.model);
          }
        }
        return next;
      });
    } catch (err) {
      if (!mountedRef.current || seq !== seqRef.current) return;
      setProbeError(extractErrorMessage(err));
    } finally {
      if (mountedRef.current && seq === seqRef.current) {
        setIsProbing(false);
      }
    }
  };

  const toggleApplyModel = (model: string) => {
    setApplySelected((prev) => {
      const next = new Set(prev);
      if (next.has(model)) next.delete(model);
      else next.add(model);
      return next;
    });
  };

  const passedModels = Object.values(results).filter((r) => r.success);

  return (
    <div className="space-y-4">
      <div className="space-y-1">
        <DialogTitle>
          {t("providerForm.probeModels.title", {
            defaultValue: "测试可用模型",
          })}
        </DialogTitle>
        <DialogDescription>
          {t("providerForm.probeModels.description", {
            defaultValue:
              "勾选常见或自定义模型并发起最小推理测试，将测试通过的模型一键添加到当前卡片。",
          })}
        </DialogDescription>
      </div>

      {/* 自定义模型追加 */}
      <div className="flex gap-2">
        <Input
          value={customInput}
          onChange={(e) => setCustomInput(e.target.value)}
          onKeyDown={(e) => {
            if (e.key === "Enter") {
              e.preventDefault();
              handleAddCustom();
            }
          }}
          placeholder={t("providerForm.probeModels.customPlaceholder", {
            defaultValue: "输入自定义模型名（支持逗号分隔），回车添加...",
          })}
          className="h-8 flex-1 font-mono text-caption"
        />
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="h-8 gap-1"
          onClick={handleAddCustom}
          disabled={!customInput.trim()}
        >
          <Plus className="h-3.5 w-3.5" />
          {t("common.add", { defaultValue: "添加" })}
        </Button>
      </div>

      {/* 按厂商分组的候选模型 */}
      <div className="max-h-60 space-y-3 overflow-y-auto rounded-md border border-border-default p-3">
        {allGroups.map((group) => {
          const allChecked =
            group.models.length > 0 &&
            group.models.every((m) => probeSelected.has(m));
          return (
            <div key={group.vendor} className="space-y-1.5">
              <div className="flex items-center justify-between">
                <span className="text-caption font-semibold text-fg-2">
                  {group.label}
                </span>
                <button
                  type="button"
                  onClick={() => toggleGroup(group.models)}
                  className="text-caption text-primary hover:underline"
                >
                  {allChecked
                    ? t("providerForm.probeModels.unselectGroup", {
                        defaultValue: "取消全选",
                      })
                    : t("providerForm.probeModels.selectGroup", {
                        defaultValue: "全选本组",
                      })}
                </button>
              </div>
              <div className="grid grid-cols-2 gap-1.5 sm:grid-cols-3">
                {group.models.map((model) => {
                  const res = results[model];
                  const isConfigured = configuredSet.has(model);
                  return (
                    <label
                      key={model}
                      className={cn(
                        "flex cursor-pointer items-center gap-1.5 rounded border px-2 py-1 text-caption transition-colors",
                        probeSelected.has(model)
                          ? "border-primary/40 bg-primary/5 text-fg-1"
                          : "border-border-default bg-bg-1 text-fg-2 hover:bg-bg-2",
                      )}
                    >
                      <input
                        type="checkbox"
                        className={CHECKBOX_CLASS}
                        checked={probeSelected.has(model)}
                        onChange={() => toggleProbeModel(model)}
                      />
                      <span className="min-w-0 flex-1 truncate font-mono">
                        {model}
                      </span>
                      {res &&
                        (res.success ? (
                          <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-success-text" />
                        ) : (
                          <XCircle className="h-3.5 w-3.5 shrink-0 text-danger-text" />
                        ))}
                      {isConfigured && !res && (
                        <span className="shrink-0 text-[10px] text-fg-3">
                          {t("providerForm.probeModels.exists", {
                            defaultValue: "已有",
                          })}
                        </span>
                      )}
                    </label>
                  );
                })}
              </div>
            </div>
          );
        })}
      </div>

      {/* 测试动作条 */}
      <div className="flex items-center justify-between gap-2">
        <span className="text-caption text-fg-2">
          {t("providerForm.probeModels.selectedCount", {
            count: probeSelected.size,
            defaultValue: `已选 ${probeSelected.size} 个待测模型`,
          })}
        </span>
        <Button
          type="button"
          size="sm"
          disabled={isProbing || probeSelected.size === 0}
          onClick={() => void handleRunProbe()}
          className="gap-1.5"
        >
          {isProbing ? (
            <Loader2 className="h-3.5 w-3.5 animate-spin" />
          ) : (
            <FlaskConical className="h-3.5 w-3.5" />
          )}
          {isProbing
            ? t("providerForm.probeModels.probing", {
                defaultValue: "正在并发测试...",
              })
            : t("providerForm.probeModels.startProbe", {
                defaultValue: "开始并发测试",
              })}
        </Button>
      </div>

      {probeError && (
        <div className="rounded-md border border-danger-border bg-danger-soft px-3 py-2 text-caption text-danger-text">
          {probeError}
        </div>
      )}

      {/* 测试结果与回填勾选 */}
      {Object.keys(results).length > 0 && (
        <div className="space-y-1.5">
          <div className="flex items-center justify-between text-caption text-fg-2">
            <span>
              {t("providerForm.probeModels.resultsTitle", {
                passed: passedModels.length,
                total: Object.keys(results).length,
                defaultValue: `测试结果（通过 ${passedModels.length}/${Object.keys(results).length}）`,
              })}
            </span>
            <span className="text-fg-3">
              {t("providerForm.probeModels.resultsHint", {
                defaultValue: "勾选要添加到卡片列表的可用模型",
              })}
            </span>
          </div>
          <div className="max-h-40 divide-y divide-border-default overflow-y-auto rounded-md border border-border-default">
            {Object.values(results).map((res) => {
              const alreadyExists = configuredSet.has(res.model);
              return (
                <label
                  key={res.model}
                  className="flex cursor-pointer items-start justify-between gap-2 px-3 py-2 text-caption hover:bg-bg-1"
                >
                  <div className="flex min-w-0 flex-1 items-start gap-2">
                    <input
                      type="checkbox"
                      className={cn(CHECKBOX_CLASS, "mt-0.5")}
                      checked={applySelected.has(res.model)}
                      onChange={() => toggleApplyModel(res.model)}
                    />
                    <div className="min-w-0 flex-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="font-mono font-medium text-fg-1">
                          {res.model}
                        </span>
                        {alreadyExists && (
                          <span className="rounded bg-bg-2 px-1.5 py-0.5 text-[10px] text-fg-3">
                            {t("providerForm.probeModels.alreadyInCard", {
                              defaultValue: "已在卡片中",
                            })}
                          </span>
                        )}
                      </div>
                      {!res.success && res.message && (
                        <p className="break-all text-danger-text">
                          {res.message}
                        </p>
                      )}
                    </div>
                  </div>
                  <span
                    className={cn(
                      "shrink-0 rounded-full px-2 py-0.5 text-badge",
                      res.success
                        ? "bg-success-soft text-success-text"
                        : "bg-danger-soft text-danger-text",
                    )}
                  >
                    {res.success
                      ? t("provider.modelProbe.ok", { defaultValue: "连通" })
                      : t("provider.modelProbe.fail", { defaultValue: "不通" })}
                    {res.httpStatus ? ` · ${res.httpStatus}` : ""}
                    {res.latencyMs != null ? ` · ${res.latencyMs}ms` : ""}
                  </span>
                </label>
              );
            })}
          </div>
        </div>
      )}

      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" onClick={onCancel}>
          {t("common.cancel", { defaultValue: "取消" })}
        </Button>
        <Button
          type="button"
          disabled={applySelected.size === 0}
          onClick={() => onAddModels(Array.from(applySelected))}
        >
          {t("providerForm.probeModels.addSelected", {
            count: applySelected.size,
            defaultValue: `添加所选模型 (${applySelected.size})`,
          })}
        </Button>
      </div>
    </div>
  );
}
