/**
 * 预设在所属分类里的排序权重（按预设的 `name` 查）。
 * 先按权重从小到大，权重相同再按显示名排；没登记的权重为 0。
 */
export const PRESET_SORT_WEIGHTS: Record<string, number> = {
  // Flexem 预设前置到「第三方平台」分组首屏（三处命名各自登记）。
  "Flexem-Claude": -10,
  "Flexem-GPT/Gemini/DS": -10,
  "Flexem-GPT/Gemini/DS(codex)": -10,
};
