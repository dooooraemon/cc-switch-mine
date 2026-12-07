/**
 * 预设在所属分类里的排序权重（按预设的 `name` 查）。
 * 先按权重从小到大，权重相同再按显示名排；没登记的权重为 0。
 */
export const PRESET_SORT_WEIGHTS: Record<string, number> = {
  // Flexem 预设前置到「第三方平台」分组首屏（按预设名登记，7 条预设去重后
  // 共 4 个键；Flexem-Claude、Flexem-Claude/Gemini/DS、Flexem-GPT 为
  // Claude Code / Claude Desktop / Codex 之间的同名共享预设）。
  "Flexem-Claude": -10,
  "Flexem-Claude/Gemini/DS": -10,
  "Flexem-GPT": -10,
  "Flexem-GPT/Gemini/DS(codex)": -10,
};
