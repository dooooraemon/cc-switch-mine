import { useTranslation } from "react-i18next";
import type { Settings } from "@/types";
import type { ProxyStackSubagentModel } from "@/types/proxy";
import {
  Select,
  SelectContent,
  SelectItem,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select";
import { SettingsSwitchRow } from "@/components/settings/SettingsLayout";

// Radix Select 不收空值：该哨兵代表「跟随主模型（不写 CLAUDE_CODE_SUBAGENT_MODEL）」。
const FOLLOW_MAIN = "__follow_main__";

// 同上：思考强度也用一个哨兵表示「跟随默认（不写 claudeStackSubagentReasoningEffort）」。
const FOLLOW_DEFAULT_EFFORT = "__follow_default__";

/** 子代理思考强度可选档位（与后端 `settings::CLAUDE_SUBAGENT_EFFORTS` 一致）。 */
export const CLAUDE_SUBAGENT_EFFORT_OPTIONS = [
  "off",
  "low",
  "medium",
  "high",
  "xhigh",
  "max",
] as const;

const warningClass =
  "rounded-control bg-warning-soft px-3 py-2 text-caption text-warning-text";

export interface ClaudeStackSubagentValue {
  model?: string;
  force: boolean;
  disableFork: boolean;
  reasoningEffort?: string;
}

export function claudeStackSubagentSettings(
  value: ClaudeStackSubagentValue,
): Partial<Settings> {
  return {
    claudeStackSubagentModel: value.model,
    claudeStackSubagentModelForce: value.force,
    claudeStackDisableForkSubagent: value.disableFork,
    claudeStackSubagentReasoningEffort: value.reasoningEffort,
  };
}

export function claudeStackSubagentValue(
  settings?: Settings,
): ClaudeStackSubagentValue {
  return {
    model: settings?.claudeStackSubagentModel || undefined,
    force: settings?.claudeStackSubagentModelForce ?? false,
    disableFork: settings?.claudeStackDisableForkSubagent ?? false,
    reasoningEffort: settings?.claudeStackSubagentReasoningEffort || undefined,
  };
}

export function sameClaudeStackSubagent(
  a: ClaudeStackSubagentValue,
  b: ClaudeStackSubagentValue,
): boolean {
  return (
    a.model === b.model &&
    a.force === b.force &&
    a.disableFork === b.disableFork &&
    a.reasoningEffort === b.reasoningEffort
  );
}

interface ClaudeStackSubagentFieldsProps {
  models: ProxyStackSubagentModel[];
  value: ClaudeStackSubagentValue;
  onChange: (next: ClaudeStackSubagentValue) => void;
  disabled?: boolean;
}

export function ClaudeStackSubagentFields({
  models,
  value,
  onChange,
  disabled,
}: ClaudeStackSubagentFieldsProps) {
  const { t } = useTranslation();
  const { model, force, disableFork, reasoningEffort } = value;
  const selected = models.find((candidate) => candidate.id === model);
  const unavailable = model !== undefined && selected === undefined;
  // 手写的未知档位原样列出，免得被下拉吞掉。
  const unknownEffort =
    !!reasoningEffort &&
    !(CLAUDE_SUBAGENT_EFFORT_OPTIONS as readonly string[]).includes(
      reasoningEffort,
    );

  const modelLabel = t("mode.claudeStackSettings.subagentModel", {
    defaultValue: "子代理模型",
  });
  const effortLabel = t("mode.claudeStackSettings.subagentReasoningEffort", {
    defaultValue: "子代理思考强度",
  });

  return (
    <div className="space-y-3">
      <div className="space-y-1.5">
        <label className="text-caption font-semibold text-fg-2">
          {modelLabel}
        </label>
        <Select
          value={model ?? FOLLOW_MAIN}
          onValueChange={(next) =>
            onChange({
              ...value,
              model: next === FOLLOW_MAIN ? undefined : next,
            })
          }
          disabled={disabled}
        >
          <SelectTrigger className="h-9" aria-label={modelLabel}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent className="z-[70]">
            <SelectItem value={FOLLOW_MAIN}>
              {t("mode.stackSettings.followMain", {
                defaultValue: "跟随主模型",
              })}
            </SelectItem>
            {models.map((candidate) => (
              <SelectItem key={candidate.id} value={candidate.id}>
                {candidate.displayName}
              </SelectItem>
            ))}
            {unavailable && (
              <SelectItem value={model}>
                {t("mode.stackSettings.unavailableOption", {
                  model,
                  defaultValue: "{{model}}（当前不可用）",
                })}
              </SelectItem>
            )}
          </SelectContent>
        </Select>
        {models.length === 0 && (
          <p className="text-caption text-fg-3">
            {t("mode.stackSettings.noModels", {
              defaultValue: "当前聚合名单里还没有可用模型。",
            })}
          </p>
        )}
      </div>

      {unavailable && (
        <p
          data-testid="claude-stack-subagent-unavailable"
          className={warningClass}
        >
          {t("mode.claudeStackSettings.subagentUnavailable", {
            defaultValue:
              "之前选择的子代理模型当前不在聚合列表里：暂不写入 CLAUDE_CODE_SUBAGENT_MODEL，等对应卡片加回模型后自动恢复。",
          })}
        </p>
      )}

      <div className="space-y-1.5">
        <label className="text-caption font-semibold text-fg-2">
          {effortLabel}
        </label>
        <Select
          value={reasoningEffort || FOLLOW_DEFAULT_EFFORT}
          onValueChange={(next) =>
            onChange({
              ...value,
              reasoningEffort:
                next === FOLLOW_DEFAULT_EFFORT ? undefined : next,
            })
          }
          disabled={disabled}
        >
          <SelectTrigger className="h-9" aria-label={effortLabel}>
            <SelectValue />
          </SelectTrigger>
          <SelectContent className="z-[70]">
            <SelectItem value={FOLLOW_DEFAULT_EFFORT}>
              {t("mode.claudeStackSettings.followDefaultEffort", {
                defaultValue: "跟随默认",
              })}
            </SelectItem>
            {unknownEffort && (
              <SelectItem value={reasoningEffort as string}>
                {reasoningEffort}
              </SelectItem>
            )}
            {CLAUDE_SUBAGENT_EFFORT_OPTIONS.map((effort) => (
              <SelectItem key={effort} value={effort}>
                {t(`mode.claudeStackSettings.effort_${effort}`, {
                  defaultValue: effort === "off" ? "关闭思考" : effort,
                })}
              </SelectItem>
            ))}
          </SelectContent>
        </Select>
        <p className="text-caption text-fg-3">
          {t("mode.claudeStackSettings.subagentReasoningEffortHint", {
            defaultValue:
              "仅在路由或聚合模式下由本地代理改写子代理请求的思考强度；直连模式不生效。",
          })}
        </p>
      </div>

      <SettingsSwitchRow
        label={t("mode.claudeStackSettings.forceSubagentModel", {
          defaultValue: "强制指定子代理模型",
        })}
        description={t("mode.claudeStackSettings.forceSubagentModelHint", {
          defaultValue:
            '写入 CLAUDE_CODE_SUBAGENT_MODEL_FORCE="1"，忽略模型自带的子代理路由覆盖。',
        })}
        checked={force}
        onCheckedChange={(checked) => onChange({ ...value, force: checked })}
        disabled={disabled}
      />

      <SettingsSwitchRow
        label={t("mode.claudeStackSettings.disableForkSubagent", {
          defaultValue: "禁止 Fork 子代理",
        })}
        description={t("mode.claudeStackSettings.disableForkSubagentHint", {
          defaultValue:
            '写入 CLAUDE_CODE_FORK_SUBAGENT="0"，禁止子代理通过 fork 方式继承上下文。',
        })}
        checked={disableFork}
        onCheckedChange={(checked) =>
          onChange({ ...value, disableFork: checked })
        }
        disabled={disabled}
      />
    </div>
  );
}
