/**
 * 预设搜索的别名（中文名、公司名、旧名）：按预设的 `name` 查。只用于添加供应商时的搜索，
 * 不参与显示。
 */
export const PRESET_SEARCH_ALIASES: Record<string, string> = {
  "Claude Official": "anthropic claude",
  "Claude Desktop Official": "anthropic claude desktop",
  "OpenAI Official": "chatgpt openai gpt codex",
  "Google Official": "google antigravity agy gemini",
  Codex: "chatgpt openai gpt",
  "GitHub Copilot": "copilot",
};
