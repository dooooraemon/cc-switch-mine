import { useTranslation } from "react-i18next";
import { HelpTip } from "@/components/ui/help-tip";
import { Checkbox } from "@/components/ui/checkbox";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { CLAUDE_SUBAGENT_EFFORT_OPTIONS } from "@/components/providers/mode/ClaudeStackSubagentFields";
import type { ClaudeStackModelRow } from "./ClaudeStackModelsField";
import {
  hasClaudeOneMMarker,
  setClaudeOneMMarker,
  stripClaudeOneMMarker,
} from "./hooks/useModelState";

// Radix Select 不收空值：该哨兵代表「跟随主模型（不写 CLAUDE_CODE_SUBAGENT_MODEL）」。
const FOLLOW_MAIN = "__follow_main__";
// 子代理思考强度「跟随默认」同样需要一个哨兵。
const FOLLOW_DEFAULT_EFFORT = "__follow_default__";

interface ClaudeCardSubagentFieldsProps {
  /** 当前卡片的模型行：子代理模型下拉的选项来源。 */
  rows: ClaudeStackModelRow[];
  /** `env.CLAUDE_CODE_SUBAGENT_MODEL`，空串 = 跟随主模型。 */
  subagentModel: string;
  onSubagentModelChange: (value: string) => void;
  /** `env.CLAUDE_CODE_SUBAGENT_MODEL_FORCE === "1"`。 */
  forceSubagentModel: boolean;
  onForceSubagentModelChange: (checked: boolean) => void;
  /** `env.CLAUDE_CODE_FORK_SUBAGENT === "0"`。 */
  disableForkSubagent: boolean;
  onDisableForkSubagentChange: (checked: boolean) => void;
  /** `meta.claudeSubagentReasoningEffort`，空串 = 跟随默认。 */
  reasoningEffort: string;
  onReasoningEffortChange: (value: string) => void;
}

/**
 * Claude 卡片的子代理配置区（模型列表下方，classic / stack 布局共用，仅非官方卡显示）。
 * 前三个 env 字段由 ProviderForm 从底部 JSON 实时派生，改这里也立即回写 JSON。
 */
export function ClaudeCardSubagentFields({
  rows,
  subagentModel,
  onSubagentModelChange,
  forceSubagentModel,
  onForceSubagentModelChange,
  disableForkSubagent,
  onDisableForkSubagentChange,
  reasoningEffort,
  onReasoningEffortChange,
}: ClaudeCardSubagentFieldsProps) {
  const { t } = useTranslation();

  // 模型选项按去掉 1M 标记后的 ID 去重；带标记的显示 [1m]。
  const options: Array<{ id: string; label: string }> = [];
  const seen = new Set<string>();
  for (const row of rows) {
    const raw = row.model.trim();
    const base = stripClaudeOneMMarker(raw).trim();
    if (!base || seen.has(base)) continue;
    seen.add(base);
    const oneM = row.oneM === true || hasClaudeOneMMarker(raw);
    const id = setClaudeOneMMarker(base, oneM);
    const name = row.displayName?.trim() || base;
    options.push({
      id,
      label: oneM ? `${name} [1m]` : name,
    });
  }
  // 精确匹配优先；JSON 里写了不带 [1m] 的同一个模型也认，避免误报“不在列表”。
  const normalizedSubagentModel = stripClaudeOneMMarker(subagentModel).trim();
  const selected =
    options.find((option) => option.id === subagentModel) ??
    options.find(
      (option) =>
        stripClaudeOneMMarker(option.id).trim() === normalizedSubagentModel,
    );
  const unavailable = !!subagentModel && selected === undefined;
  const selectValue = selected?.id ?? subagentModel;

  const modelLabel = t("providerForm.cardSubagentModel", {
    defaultValue: "子代理模型",
  });
  const effortLabel = t("providerForm.cardSubagentReasoningEffort", {
    defaultValue: "子代理思考强度",
  });

  return (
    <div className="space-y-3 border-t border-border pt-4">
      <div className="space-y-1">
        <div className="flex items-center gap-0.5">
          <span className="text-sm font-medium leading-none text-fg-1">
            {t("providerForm.cardSubagentTitle", {
              defaultValue: "子代理配置",
            })}
          </span>
          <HelpTip
            title={t("providerForm.cardSubagentTitle", {
              defaultValue: "子代理配置",
            })}
          >
            {t("providerForm.cardSubagentHelp", {
              defaultValue:
                "这张卡片派出的子代理使用的模型、强制指定与 Fork 策略，实时写入下方 JSON 的 env；思考强度保存在卡片元数据里，仅在路由或聚合模式下由本地代理生效，直连模式不生效。",
            })}
          </HelpTip>
        </div>
      </div>

      <div className="space-y-1.5">
        <label className="text-caption font-semibold text-fg-2">
          {modelLabel}
        </label>
        <Select
          value={selectValue || FOLLOW_MAIN}
          onValueChange={(next) =>
            onSubagentModelChange(next === FOLLOW_MAIN ? "" : next)
          }
        >
          <SelectTrigger className="h-9" aria-label={modelLabel}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent className="z-[70]">
            <SelectItem value={FOLLOW_MAIN}>
              {t("providerForm.cardSubagentFollowMain", {
                defaultValue: "跟随主模型",
              })}
            </SelectItem>
            {options.map((option) => (
              <SelectItem key={option.id} value={option.id}>
                {option.label}
              </SelectItem>
            ))}
            {unavailable && (
              <SelectItem value={subagentModel}>
                {t("providerForm.cardSubagentUnavailable", {
                  model: subagentModel,
                  defaultValue: "{{model}}（不在模型列表中）",
                })}
              </SelectItem>
            )}
          </SelectContent>
        </Select>
        <p className="text-caption text-fg-3">
          {t("providerForm.cardSubagentModelHint", {
            defaultValue:
              "写入 CLAUDE_CODE_SUBAGENT_MODEL；跟随主模型时删除该键。",
          })}
        </p>
      </div>

      <div className="flex items-center gap-1">
        <label className="flex items-center gap-2 text-sm text-fg-2">
          <Checkbox
            checked={forceSubagentModel}
            onCheckedChange={(checked) =>
              onForceSubagentModelChange(checked === true)
            }
          />
          <span>
            {t("providerForm.cardSubagentForce", {
              defaultValue: "强制指定子代理模型",
            })}
          </span>
        </label>
        <HelpTip
          title={t("providerForm.cardSubagentForce", {
            defaultValue: "强制指定子代理模型",
          })}
        >
          {t("providerForm.cardSubagentForceHint", {
            defaultValue:
              '写入 CLAUDE_CODE_SUBAGENT_MODEL_FORCE="1"，忽略模型自带的子代理路由覆盖。',
          })}
        </HelpTip>
      </div>

      <div className="flex items-center gap-1">
        <label className="flex items-center gap-2 text-sm text-fg-2">
          <Checkbox
            checked={disableForkSubagent}
            onCheckedChange={(checked) =>
              onDisableForkSubagentChange(checked === true)
            }
          />
          <span>
            {t("providerForm.cardSubagentDisableFork", {
              defaultValue: "禁止 Fork 子代理",
            })}
          </span>
        </label>
        <HelpTip
          title={t("providerForm.cardSubagentDisableFork", {
            defaultValue: "禁止 Fork 子代理",
          })}
        >
          {t("providerForm.cardSubagentDisableForkHint", {
            defaultValue:
              '写入 CLAUDE_CODE_FORK_SUBAGENT="0"，禁止子代理通过 fork 方式继承上下文。',
          })}
        </HelpTip>
      </div>

      <div className="space-y-1.5">
        <div className="flex items-center gap-0.5">
          <label className="text-caption font-semibold text-fg-2">
            {effortLabel}
          </label>
          <HelpTip title={effortLabel}>
            {t("providerForm.cardSubagentReasoningEffortHint", {
              defaultValue:
                "仅在路由或聚合模式下由本地代理改写子代理请求的思考强度；直连模式不生效。",
            })}
          </HelpTip>
        </div>
        <Select
          value={reasoningEffort || FOLLOW_DEFAULT_EFFORT}
          onValueChange={(next) =>
            onReasoningEffortChange(next === FOLLOW_DEFAULT_EFFORT ? "" : next)
          }
        >
          <SelectTrigger className="h-9" aria-label={effortLabel}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent className="z-[70]">
            <SelectItem value={FOLLOW_DEFAULT_EFFORT}>
              {t("providerForm.cardSubagentFollowDefault", {
                defaultValue: "跟随默认",
              })}
            </SelectItem>
            {reasoningEffort &&
              !(CLAUDE_SUBAGENT_EFFORT_OPTIONS as readonly string[]).includes(
                reasoningEffort,
              ) && (
                <SelectItem value={reasoningEffort}>
                  {reasoningEffort}
                </SelectItem>
              )}
            {CLAUDE_SUBAGENT_EFFORT_OPTIONS.map((effort) => (
              <SelectItem key={effort} value={effort}>
                {t(`providerForm.cardSubagentEffort_${effort}`, {
                  defaultValue: effort === "off" ? "关闭思考" : effort,
                })}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <p className="text-caption text-fg-3">
          {t("providerForm.cardSubagentReasoningEffortHint", {
            defaultValue:
              "仅在路由或聚合模式下由本地代理改写子代理请求的思考强度；直连模式不生效。",
          })}
        </p>
      </div>
    </div>
  );
}
