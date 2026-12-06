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

const warningClass =
  "rounded-control bg-warning-soft px-3 py-2 text-caption text-warning-text";

export interface ClaudeStackSubagentValue {
  model?: string;
  force: boolean;
  disableFork: boolean;
}

export function claudeStackSubagentSettings(
  value: ClaudeStackSubagentValue,
): Partial<Settings> {
  return {
    claudeStackSubagentModel: value.model,
    claudeStackSubagentModelForce: value.force,
    claudeStackDisableForkSubagent: value.disableFork,
  };
}

export function claudeStackSubagentValue(
  settings?: Settings,
): ClaudeStackSubagentValue {
  return {
    model: settings?.claudeStackSubagentModel || undefined,
    force: settings?.claudeStackSubagentModelForce ?? false,
    disableFork: settings?.claudeStackDisableForkSubagent ?? false,
  };
}

export function sameClaudeStackSubagent(
  a: ClaudeStackSubagentValue,
  b: ClaudeStackSubagentValue,
): boolean {
  return (
    a.model === b.model &&
    a.force === b.force &&
    a.disableFork === b.disableFork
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
  const { model, force, disableFork } = value;
  const selected = models.find((candidate) => candidate.id === model);
  const unavailable = model !== undefined && selected === undefined;

  const modelLabel = t("mode.claudeStackSettings.subagentModel", {
    defaultValue: "子代理模型",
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
        <p data-testid="claude-stack-subagent-unavailable" className={warningClass}>
          {t("mode.claudeStackSettings.subagentUnavailable", {
            defaultValue:
              "之前选择的子代理模型当前不在聚合列表里：暂不写入 CLAUDE_CODE_SUBAGENT_MODEL，等对应卡片加回模型后自动恢复。",
          })}
        </p>
      )}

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
