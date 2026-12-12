import { useTranslation } from "react-i18next";
import { Plus, Trash2 } from "lucide-react";
import { Button } from "@/components/ui/button";
import { HelpTip } from "@/components/ui/help-tip";
import { HoverTip } from "@/components/ui/hover-tip";
import { Checkbox } from "@/components/ui/checkbox";
import { FormLabel } from "@/components/ui/form";
import { ImeSafeInput } from "@/components/ui/ime-safe-input";
import { Input } from "@/components/ui/input";
import type { FetchedModel } from "@/lib/api/model-fetch";
import type { ClaudeStackModel } from "@/types";
import {
  FetchedModelPicker,
  type FetchedModelSelection,
} from "./FetchedModelPicker";
import {
  ProbeModelsPicker,
  type ProbeConfigSnapshot,
} from "./ProbeModelsPicker";
import { ModelDropdown } from "./shared";
import {
  hasClaudeOneMMarker,
  stripClaudeOneMMarker,
} from "./hooks/useModelState";

/** 表单里的一行：多一个只在前端用的行 id，删行时输入框不串位。 */
export type ClaudeStackModelRow = ClaudeStackModel & { rowId: string };

/** 未勾选 1M 时的默认自动压缩阈值。 */
export const DEFAULT_AUTO_COMPACT_WINDOW = 170000;
/** 勾选 1M 时的默认自动压缩阈值。 */
export const DEFAULT_ONE_M_AUTO_COMPACT_WINDOW = 850000;

/** 按 1M 状态取默认自动压缩阈值。 */
export function defaultAutoCompactWindow(oneM: boolean): number {
  return oneM ? DEFAULT_ONE_M_AUTO_COMPACT_WINDOW : DEFAULT_AUTO_COMPACT_WINDOW;
}

/**
 * 切换 1M 勾选时自动压缩阈值怎么变：当前没填、或正是两档默认值之一时，换成目标档的默认值；
 * 用户自己填的其他整数原样保留，不被覆盖。
 */
export function resolveAutoCompactWindowOnOneMToggle(
  current: number | undefined,
  nextOneM: boolean,
): number | undefined {
  if (
    current === undefined ||
    current === DEFAULT_AUTO_COMPACT_WINDOW ||
    current === DEFAULT_ONE_M_AUTO_COMPACT_WINDOW
  ) {
    return defaultAutoCompactWindow(nextOneM);
  }
  return current;
}

let nextRowId = 0;

export function createClaudeStackModelRow(
  seed?: Partial<ClaudeStackModel>,
): ClaudeStackModelRow {
  nextRowId += 1;
  return { model: "", ...seed, rowId: `stack-model-${nextRowId}` };
}

function validAutoCompactWindow(value: unknown): number | undefined {
  if (typeof value !== "number" || !Number.isFinite(value)) return undefined;
  const floored = Math.floor(value);
  return floored > 0 ? floored : undefined;
}

/**
 * 存进 `meta.stackModels` 的样子：去掉空行，模型名里写的 `[1M]` 换成 `oneM`，同名的合并
 * （有一处勾了 1M 就按 1M，显示名和自动压缩阈值取第一个填了的）。
 */
export function normalizeClaudeStackModels(
  rows: ClaudeStackModel[],
): ClaudeStackModel[] {
  const result: ClaudeStackModel[] = [];
  for (const row of rows) {
    const raw = row.model.trim();
    const model = stripClaudeOneMMarker(raw).trim();
    if (!model) continue;
    const oneM = row.oneM === true || hasClaudeOneMMarker(raw);
    const displayName = row.displayName?.trim() || undefined;
    const autoCompactWindow = validAutoCompactWindow(row.autoCompactWindow);
    const existing = result.find((entry) => entry.model === model);
    if (existing) {
      if (oneM) existing.oneM = true;
      if (!existing.displayName && displayName) {
        existing.displayName = displayName;
      }
      if (
        existing.autoCompactWindow === undefined &&
        autoCompactWindow !== undefined
      ) {
        existing.autoCompactWindow = autoCompactWindow;
      }
      continue;
    }
    result.push({
      model,
      ...(displayName ? { displayName } : {}),
      ...(oneM ? { oneM: true } : {}),
      ...(autoCompactWindow !== undefined ? { autoCompactWindow } : {}),
    });
  }
  return result;
}

function readAutoCompactWindowFromSettings(
  modelSettings: Record<string, unknown> | undefined,
  model: string,
  oneM: boolean,
): number | undefined {
  if (!modelSettings) return undefined;
  const candidates = oneM
    ? [`${model}[1m]`, `${model}[1M]`, model]
    : [model, `${model}[1m]`, `${model}[1M]`];
  for (const key of candidates) {
    const entry = modelSettings[key];
    if (entry && typeof entry === "object" && !Array.isArray(entry)) {
      const val = validAutoCompactWindow(
        (entry as Record<string, unknown>).autoCompactWindow,
      );
      if (val !== undefined) return val;
    }
  }
  return undefined;
}

/** 模型映射里的字段：`ANTHROPIC_MODEL` 和各档，按后端 `mode::stack::mapped_models` 的顺序。 */
const MAPPED_MODEL_FIELDS: Array<[string, string | null]> = [
  ["ANTHROPIC_MODEL", null],
  ["ANTHROPIC_DEFAULT_OPUS_MODEL", "ANTHROPIC_DEFAULT_OPUS_MODEL_NAME"],
  ["ANTHROPIC_DEFAULT_SONNET_MODEL", "ANTHROPIC_DEFAULT_SONNET_MODEL_NAME"],
  ["ANTHROPIC_DEFAULT_HAIKU_MODEL", "ANTHROPIC_DEFAULT_HAIKU_MODEL_NAME"],
  ["ANTHROPIC_DEFAULT_FABLE_MODEL", "ANTHROPIC_DEFAULT_FABLE_MODEL_NAME"],
];

/**
 * 没配列表时后端发布的模型（和 `mode::stack::mapped_models` 一致）：模型映射里的主模型和
 * 各档，按去掉 1M 标记后的名字去重，有一处带标记就按 1M，显示名取对应档位的，并回读
 * `modelSettings` 中对应的 `autoCompactWindow`。
 */
export function claudeStackModelsFromEnv(
  env: Record<string, unknown> | undefined,
  modelSettings?: Record<string, unknown>,
): ClaudeStackModel[] {
  const rows: ClaudeStackModel[] = [];
  for (const [modelKey, nameKey] of MAPPED_MODEL_FIELDS) {
    const raw = env?.[modelKey];
    if (typeof raw !== "string") continue;
    const nameRaw = nameKey ? env?.[nameKey] : undefined;
    rows.push({
      model: raw,
      displayName: typeof nameRaw === "string" ? nameRaw : undefined,
    });
  }
  return normalizeClaudeStackModels(rows).map((entry) => {
    const autoCompactWindow = readAutoCompactWindowFromSettings(
      modelSettings,
      entry.model,
      entry.oneM === true,
    );
    return autoCompactWindow !== undefined
      ? { ...entry, autoCompactWindow }
      : entry;
  });
}

/**
 * 从 Claude settingsConfig 提取多模型列表：优先读取 `modelPicker.options`，没有时按旧四档
 * `env` 导入，并统一从 `modelSettings` 回读 `autoCompactWindow`。
 */
export function claudeModelsFromConfig(
  settingsConfig: Record<string, unknown> | undefined,
): ClaudeStackModel[] {
  const modelSettings =
    settingsConfig?.modelSettings &&
    typeof settingsConfig.modelSettings === "object" &&
    !Array.isArray(settingsConfig.modelSettings)
      ? (settingsConfig.modelSettings as Record<string, unknown>)
      : undefined;
  const picker =
    settingsConfig?.modelPicker &&
    typeof settingsConfig.modelPicker === "object" &&
    !Array.isArray(settingsConfig.modelPicker)
      ? (settingsConfig.modelPicker as Record<string, unknown>)
      : undefined;
  const options = Array.isArray(picker?.options) ? picker.options : null;
  if (options && options.length > 0) {
    const rows: ClaudeStackModel[] = [];
    for (const item of options) {
      if (!item || typeof item !== "object" || Array.isArray(item)) continue;
      const option = item as Record<string, unknown>;
      if (typeof option.model !== "string" || !option.model.trim()) continue;
      const label =
        typeof option.label === "string" && option.label.trim()
          ? option.label.trim()
          : undefined;
      const rawModel = option.model.trim();
      const base = stripClaudeOneMMarker(rawModel).trim();
      const oneM = hasClaudeOneMMarker(rawModel);
      const autoCompactWindow = readAutoCompactWindowFromSettings(
        modelSettings,
        base,
        oneM,
      );
      rows.push({
        model: rawModel,
        ...(label && label !== base ? { displayName: label } : {}),
        ...(oneM ? { oneM: true } : {}),
        ...(autoCompactWindow !== undefined ? { autoCompactWindow } : {}),
      });
    }
    return normalizeClaudeStackModels(rows);
  }
  const env =
    settingsConfig?.env &&
    typeof settingsConfig.env === "object" &&
    !Array.isArray(settingsConfig.env)
      ? (settingsConfig.env as Record<string, unknown>)
      : undefined;
  return claudeStackModelsFromEnv(env, modelSettings);
}

interface ClaudeStackModelsFieldProps {
  rows: ClaudeStackModelRow[];
  onRowsChange: (rows: ClaudeStackModelRow[]) => void;
  /** 从上游取到的模型：批量勾选和每行的下拉都用它。 */
  fetchedModels: FetchedModel[];
  onFetchModels: () => void;
  isFetchingModels: boolean;
  /** 供应商地址：选择弹窗按它查各模型的窗口等参数。 */
  baseUrl?: string;
  /** 可选：读取当前表单探测配置，非空时在「获取模型列表」旁展示「测试可用模型」。 */
  getProbeConfig?: () => ProbeConfigSnapshot;
}

/**
 * Stack 模式下这家发布到 Claude Code 模型选择器里的模型。第一个是这家的默认模型：这家被
 * 设为默认时，Claude Code 启动、后台任务和子代理别名都用它。
 */
export function ClaudeStackModelsField({
  rows,
  onRowsChange,
  fetchedModels,
  onFetchModels,
  isFetchingModels,
  baseUrl = "",
  getProbeConfig,
}: ClaudeStackModelsFieldProps) {
  const { t } = useTranslation();

  const updateRow = (rowId: string, patch: Partial<ClaudeStackModel>) =>
    onRowsChange(
      rows.map((row) => (row.rowId === rowId ? { ...row, ...patch } : row)),
    );

  const applyFetchedModels = ({ add, remove }: FetchedModelSelection) => {
    const removed = new Set(remove);
    const kept = rows.filter(
      (row) => !removed.has(stripClaudeOneMMarker(row.model).trim()),
    );
    const configured = new Set(
      kept.map((row) => stripClaudeOneMMarker(row.model).trim()),
    );
    const additions = add
      .filter((id) => !configured.has(id))
      .map((id) =>
        createClaudeStackModelRow({
          model: id,
          // 模型名自带 [1m] 标记的按 1M 档填默认阈值。
          autoCompactWindow: defaultAutoCompactWindow(hasClaudeOneMMarker(id)),
        }),
      );
    onRowsChange([...kept, ...additions]);
  };

  return (
    <div className="space-y-3">
      <div className="space-y-1">
        <div className="flex items-center justify-between gap-3">
          <div className="flex items-center gap-0.5">
            <FormLabel>
              {t("providerForm.stackModelsLabel", { defaultValue: "模型列表" })}
            </FormLabel>
            <HelpTip
              title={t("providerForm.stackModelsLabel", {
                defaultValue: "模型列表",
              })}
            >
              {t("providerForm.stackModelDefaultHelp", {
                defaultValue:
                  "这些模型会出现在 Claude Code 的 /model 里，选中后请求直达这家。第一行是默认模型，也会写成这张卡的 ANTHROPIC_MODEL。",
              })}
            </HelpTip>
          </div>
          <div className="flex gap-2">
            <FetchedModelPicker
              models={fetchedModels}
              configuredModelIds={rows.map((row) =>
                stripClaudeOneMMarker(row.model).trim(),
              )}
              onApply={applyFetchedModels}
              onFetch={onFetchModels}
              isFetching={isFetchingModels}
              metadataSource={{ baseUrl }}
            />
            {getProbeConfig && (
              <ProbeModelsPicker
                getProbeConfig={getProbeConfig}
                configuredModelIds={rows.map((row) =>
                  stripClaudeOneMMarker(row.model).trim(),
                )}
                onAddModels={(models) =>
                  applyFetchedModels({ add: models, remove: [] })
                }
              />
            )}
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={() =>
                onRowsChange([
                  ...rows,
                  createClaudeStackModelRow({
                    autoCompactWindow: defaultAutoCompactWindow(false),
                  }),
                ])
              }
              className="h-7 gap-1"
            >
              <Plus className="h-3.5 w-3.5" />
              {t("providerForm.addStackModel", { defaultValue: "手动添加" })}
            </Button>
          </div>
        </div>
      </div>

      {rows.length === 0 ? (
        <p className="text-xs leading-relaxed text-fg-2">
          {t("providerForm.stackModelsEmpty", {
            defaultValue:
              "未配置模型：把这家加入聚合后，模型选择器里不会多出它的模型",
          })}
        </p>
      ) : (
        <div className="space-y-2">
          <div className="hidden grid-cols-[1fr_minmax(0,1fr)_130px_64px_36px] gap-2 px-1 text-xs font-medium text-fg-2 md:grid">
            <span>
              {t("providerForm.modelDisplayNameLabel", {
                defaultValue: "显示名称",
              })}
            </span>
            <span>
              {t("providerForm.requestModelLabel", {
                defaultValue: "实际请求模型",
              })}
            </span>
            <span>
              {t("providerForm.autoCompactWindowLabel", {
                defaultValue: "自动压缩阈值",
              })}
            </span>
            <span>
              {t("providerForm.modelOneMLabel", { defaultValue: "1M" })}
            </span>
            <span />
          </div>
          {rows.map((row) => {
            const modelBase = stripClaudeOneMMarker(row.model).trim();
            return (
              <div
                key={row.rowId}
                className="grid grid-cols-1 gap-2 md:grid-cols-[1fr_minmax(0,1fr)_130px_64px_36px]"
              >
                <ImeSafeInput
                  value={row.displayName ?? ""}
                  onValueChange={(value) =>
                    updateRow(row.rowId, { displayName: value })
                  }
                  placeholder={
                    modelBase ||
                    t("providerForm.modelDisplayNamePlaceholder", {
                      defaultValue: "例如 DeepSeek V4 Pro",
                    })
                  }
                  aria-label={t("providerForm.modelDisplayNameLabel", {
                    defaultValue: "显示名称",
                  })}
                  autoComplete="off"
                />
                <div className="flex gap-1">
                  <Input
                    value={row.model}
                    onChange={(event) =>
                      updateRow(row.rowId, { model: event.target.value })
                    }
                    placeholder={t("providerForm.stackModelPlaceholder", {
                      defaultValue: "例如 deepseek-v4-pro",
                    })}
                    aria-label={t("providerForm.requestModelLabel", {
                      defaultValue: "实际请求模型",
                    })}
                    autoComplete="off"
                    className="flex-1"
                  />
                  {fetchedModels.length > 0 && (
                    <ModelDropdown
                      models={fetchedModels}
                      onSelect={(id) => updateRow(row.rowId, { model: id })}
                    />
                  )}
                </div>
                <Input
                  type="number"
                  min={1}
                  step={1}
                  value={row.autoCompactWindow ?? ""}
                  onChange={(event) => {
                    const raw = event.target.value.trim();
                    if (!raw) {
                      updateRow(row.rowId, { autoCompactWindow: undefined });
                      return;
                    }
                    const parsed = Number(raw);
                    updateRow(row.rowId, {
                      autoCompactWindow:
                        Number.isFinite(parsed) && parsed > 0
                          ? Math.floor(parsed)
                          : undefined,
                    });
                  }}
                  placeholder={t("providerForm.autoCompactWindowPlaceholder", {
                    defaultValue: "可选",
                  })}
                  aria-label={t("providerForm.autoCompactWindowLabel", {
                    defaultValue: "自动压缩阈值",
                  })}
                  autoComplete="off"
                />
                <label className="flex h-9 items-center gap-2 text-sm text-fg-2">
                  <Checkbox
                    checked={
                      row.oneM === true || hasClaudeOneMMarker(row.model)
                    }
                    onCheckedChange={(checked) => {
                      const nextOneM = checked === true;
                      updateRow(row.rowId, {
                        model: stripClaudeOneMMarker(row.model),
                        oneM: nextOneM,
                        autoCompactWindow: resolveAutoCompactWindowOnOneMToggle(
                          row.autoCompactWindow,
                          nextOneM,
                        ),
                      });
                    }}
                  />
                  {t("providerForm.modelOneMLabel", { defaultValue: "1M" })}
                </label>
                <HoverTip content={t("common.delete")}>
                  <Button
                    type="button"
                    variant="ghost"
                    size="icon"
                    onClick={() =>
                      onRowsChange(
                        rows.filter((other) => other.rowId !== row.rowId),
                      )
                    }
                    aria-label={t("common.delete")}
                    className="h-9 w-9 text-fg-2 hover:text-destructive"
                  >
                    <Trash2 className="h-4 w-4" />
                  </Button>
                </HoverTip>
              </div>
            );
          })}
        </div>
      )}
    </div>
  );
}
