import { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { useTranslation } from "react-i18next";
import {
  CheckCircle2,
  Loader2,
  RefreshCw,
  XCircle,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { V7Dialog } from "@/components/mcp/formBits";
import {
  probeProviderModels,
  type ModelProbeResult,
} from "@/lib/api/model-probe";
import type { AppId } from "@/lib/api";
import type { Provider } from "@/types";
import { extractProviderModels } from "@/utils/providerModels";
import { extractErrorMessage } from "@/utils/errorUtils";
import { cn } from "@/lib/utils";

interface ProviderModelProbeDialogProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  appId: AppId;
  provider: Provider | null;
}

export function ProviderModelProbeDialog({
  open,
  onOpenChange,
  appId,
  provider,
}: ProviderModelProbeDialogProps) {
  const { t } = useTranslation();
  const [results, setResults] = useState<Record<string, ModelProbeResult>>({});
  const [testingModels, setTestingModels] = useState<Set<string>>(new Set());
  const [globalError, setGlobalError] = useState<string | null>(null);

  const mountedRef = useRef(true);
  const sessionSeqRef = useRef(0);
  const modelSeqRef = useRef<Record<string, number>>({});

  useEffect(() => {
    mountedRef.current = true;
    return () => {
      mountedRef.current = false;
      sessionSeqRef.current += 1;
      modelSeqRef.current = {};
    };
  }, []);

  const models = useMemo(() => {
    if (!provider) return [];
    return extractProviderModels(appId, provider);
  }, [appId, provider]);

  const runProbe = useCallback(
    async (targetModels: string[]) => {
      if (!provider || targetModels.length === 0) return;
      const sessionSeq = sessionSeqRef.current;
      const reqSeqs: Record<string, number> = {};
      for (const m of targetModels) {
        const nextModelSeq = (modelSeqRef.current[m] ?? 0) + 1;
        modelSeqRef.current[m] = nextModelSeq;
        reqSeqs[m] = nextModelSeq;
      }
      setGlobalError(null);
      setTestingModels((prev) => {
        const next = new Set(prev);
        for (const m of targetModels) next.add(m);
        return next;
      });

      try {
        const list = await probeProviderModels({
          appType: appId,
          providerId: provider.id,
          models: targetModels,
        });
        if (!mountedRef.current || sessionSeq !== sessionSeqRef.current) return;
        setResults((prev) => {
          const next = { ...prev };
          for (const item of list) {
            if (modelSeqRef.current[item.model] === reqSeqs[item.model]) {
              next[item.model] = item;
            }
          }
          return next;
        });
      } catch (err) {
        if (!mountedRef.current || sessionSeq !== sessionSeqRef.current) return;
        setGlobalError(extractErrorMessage(err));
      } finally {
        if (mountedRef.current && sessionSeq === sessionSeqRef.current) {
          setTestingModels((prev) => {
            const next = new Set(prev);
            for (const m of targetModels) {
              if (modelSeqRef.current[m] === reqSeqs[m]) {
                next.delete(m);
              }
            }
            return next;
          });
        }
      }
    },
    [appId, provider],
  );

  useEffect(() => {
    sessionSeqRef.current += 1;
    modelSeqRef.current = {};
    if (!open || !provider) {
      setResults({});
      setTestingModels(new Set());
      setGlobalError(null);
      return;
    }
    setResults({});
    setTestingModels(new Set());
    setGlobalError(null);
    if (models.length > 0) {
      void runProbe(models);
    }
  }, [open, provider?.id, models, runProbe]);

  const isAnyTesting = testingModels.size > 0;
  const passedCount = models.filter((m) => results[m]?.success).length;
  const failedCount = models.filter(
    (m) => results[m] && !results[m].success,
  ).length;

  return (
    <V7Dialog open={open} width={600} onOpenChange={onOpenChange}>
      <div className="space-y-4">
        <div className="space-y-1">
          <DialogTitle>
            {t("provider.modelProbe.title", {
              defaultValue: "模型连通性测试",
            })}
            {provider ? ` · ${provider.name}` : ""}
          </DialogTitle>
          <DialogDescription>
            {t("provider.modelProbe.description", {
              defaultValue:
                "对卡片已配置的模型并发发起最小推理请求，验证鉴权、协议与模型可用性（不影响故障转移状态）。",
            })}
          </DialogDescription>
        </div>

        {models.length === 0 ? (
          <div className="rounded-md border border-border-default bg-bg-1 p-6 text-center text-body text-fg-2">
            {t("provider.modelProbe.empty", {
              defaultValue:
                "该供应商尚未配置模型，请先在编辑页面添加模型。",
            })}
          </div>
        ) : (
          <>
            <div className="flex items-center justify-between gap-2 rounded-md border border-border-default bg-bg-1 px-3 py-2 text-caption text-fg-2">
              <div className="flex items-center gap-3">
                <span>
                  {t("provider.modelProbe.total", {
                    count: models.length,
                    defaultValue: `共 ${models.length} 个模型`,
                  })}
                </span>
                <span className="text-success-text">
                  {t("provider.modelProbe.passed", {
                    count: passedCount,
                    defaultValue: `通过 ${passedCount}`,
                  })}
                </span>
                <span className="text-danger-text">
                  {t("provider.modelProbe.failed", {
                    count: failedCount,
                    defaultValue: `失败 ${failedCount}`,
                  })}
                </span>
              </div>
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="h-7 gap-1"
                disabled={isAnyTesting}
                onClick={() => void runProbe(models)}
              >
                {isAnyTesting ? (
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                ) : (
                  <RefreshCw className="h-3.5 w-3.5" />
                )}
                {t("provider.modelProbe.retestAll", {
                  defaultValue: "全部重测",
                })}
              </Button>
            </div>

            {globalError && (
              <div className="rounded-md border border-danger-border bg-danger-soft px-3 py-2 text-caption text-danger-text">
                {globalError}
              </div>
            )}

            <div className="max-h-[340px] divide-y divide-border-default overflow-y-auto rounded-md border border-border-default">
              {models.map((model) => {
                const res = results[model];
                const isTesting = testingModels.has(model);
                return (
                  <div
                    key={model}
                    className="flex items-start justify-between gap-3 px-3 py-2.5"
                  >
                    <div className="min-w-0 flex-1 space-y-1">
                      <div className="flex flex-wrap items-center gap-2">
                        <span className="truncate font-mono text-body font-medium text-fg-1">
                          {model}
                        </span>
                        {isTesting ? (
                          <span className="inline-flex items-center gap-1 rounded-full bg-bg-2 px-2 py-0.5 text-badge text-fg-2">
                            <Loader2 className="h-3 w-3 animate-spin" />
                            {t("provider.modelProbe.testing", {
                              defaultValue: "测试中",
                            })}
                          </span>
                        ) : res ? (
                          <span
                            className={cn(
                              "inline-flex items-center gap-1 rounded-full px-2 py-0.5 text-badge",
                              res.success
                                ? "bg-success-soft text-success-text"
                                : "bg-danger-soft text-danger-text",
                            )}
                          >
                            {res.success ? (
                              <CheckCircle2 className="h-3 w-3" />
                            ) : (
                              <XCircle className="h-3 w-3" />
                            )}
                            {res.success
                              ? t("provider.modelProbe.ok", {
                                  defaultValue: "连通",
                                })
                              : t("provider.modelProbe.fail", {
                                  defaultValue: "不通",
                                })}
                            {res.httpStatus ? ` · ${res.httpStatus}` : ""}
                            {res.latencyMs != null ? ` · ${res.latencyMs}ms` : ""}
                          </span>
                        ) : (
                          <span className="inline-flex items-center rounded-full bg-bg-2 px-2 py-0.5 text-badge text-fg-3">
                            {t("provider.modelProbe.pending", {
                              defaultValue: "待测试",
                            })}
                          </span>
                        )}
                      </div>
                      {res && !res.success && res.message && (
                        <p className="break-all text-caption text-danger-text">
                          {res.message}
                        </p>
                      )}
                    </div>

                    <Button
                      type="button"
                      variant="quiet"
                      size="icon-compact"
                      disabled={isTesting}
                      aria-label={t("provider.modelProbe.retestOne", {
                        model,
                        defaultValue: `重测 ${model}`,
                      })}
                      onClick={() => void runProbe([model])}
                    >
                      <RefreshCw
                        className={cn(
                          "h-3.5 w-3.5",
                          isTesting && "animate-spin",
                        )}
                      />
                    </Button>
                  </div>
                );
              })}
            </div>
          </>
        )}

        <div className="flex justify-end">
          <Button
            type="button"
            variant="outline"
            onClick={() => onOpenChange(false)}
          >
            {t("common.close", { defaultValue: "关闭" })}
          </Button>
        </div>
      </div>
    </V7Dialog>
  );
}
