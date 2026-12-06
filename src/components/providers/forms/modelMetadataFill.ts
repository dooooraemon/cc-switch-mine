// 从拉取列表选中模型后，把查到的已知参数换成各应用的字段格式补进这一行。
// 统一规则：只补空着的字段，用户填过的值一律不动；布尔和模态只往「支持」方向补。

import type { KnownModelMetadata } from "@/lib/modelMetadata";
import type { CodexCatalogModel } from "@/types";

/** 补全前后是否不同：没补上任何字段时不提示用户。 */
export const metadataFilledAnything = (before: unknown, after: unknown) =>
  JSON.stringify(before) !== JSON.stringify(after);

const isBlank = (value: unknown) =>
  value === undefined || value === null || String(value).trim() === "";

/** 只认文字和图片两种输入（Codex 的模态字段只有这两种）。 */
function textImageModalities(
  modalities: string[] | undefined,
): string[] | undefined {
  if (!modalities) return undefined;
  return modalities.includes("image") ? ["text", "image"] : ["text"];
}

export function fillCodexCatalogModel<T extends CodexCatalogModel>(
  row: T,
  metadata: KnownModelMetadata,
  knownLevels: readonly string[],
): T {
  const next = { ...row };
  if (isBlank(row.contextWindow) && metadata.contextWindow) {
    next.contextWindow = String(metadata.contextWindow);
  }
  if (!row.reasoningLevels?.length && metadata.reasoningEfforts) {
    // 按 Codex 的档位顺序排，丢掉它不认识的值。
    const levels = knownLevels.filter((level) =>
      metadata.reasoningEfforts?.includes(level),
    );
    if (levels.length > 0) next.reasoningLevels = levels;
  }
  // 只补「支持图片」：没写时后端按注册表判断、认不出就当支持；查到只收文字就写
  // ["text"] 会关掉 Codex 的图片入口，而编辑界面又没有改回来的地方（#8682）。
  if (!row.inputModalities && metadata.inputModalities?.includes("image")) {
    next.inputModalities = textImageModalities(metadata.inputModalities);
  }
  return next;
}

/** Antigravity 网关模型行里能补的字段（表单里数字是输入框的字符串）。 */
interface AgyFillableModel {
  maxTokens?: string;
  maxOutputTokens?: string;
  effortVariants?: string[];
  supportsImages?: boolean;
}

/**
 * agy 的上下文至少要是输出上限的 2 倍（否则每次对话都报错，见后端 `agy_direct`），
 * 查到的输出上限超过一半时按一半补。思考等级和 Codex 一样按 `knownLevels` 的顺序补、
 * 丢掉 agy 不认的档位（minimal、none）；当前协议用不到的档位照存，后端发布时跳过。
 */
export function fillAgyModel<T extends AgyFillableModel>(
  row: T,
  metadata: KnownModelMetadata,
  knownLevels: readonly string[],
): T {
  const next = { ...row };
  if (!row.effortVariants?.length && metadata.reasoningEfforts) {
    const levels = knownLevels.filter((level) =>
      metadata.reasoningEfforts?.includes(level),
    );
    if (levels.length > 0) next.effortVariants = levels;
  }
  const context = isBlank(row.maxTokens)
    ? metadata.contextWindow
    : Number(row.maxTokens);
  if (isBlank(row.maxTokens) && metadata.contextWindow) {
    next.maxTokens = String(metadata.contextWindow);
  }
  if (isBlank(row.maxOutputTokens) && metadata.maxOutputTokens && context) {
    next.maxOutputTokens = String(
      Math.min(metadata.maxOutputTokens, Math.floor(context / 2)),
    );
  }
  // 图片输入只往「支持」补；openai 协议下后端不投影，照存不影响
  if (metadata.inputModalities?.includes("image")) next.supportsImages = true;
  return next;
}
