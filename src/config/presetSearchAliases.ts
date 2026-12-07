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
  // 别名按词匹配，拼音 / 网关域名都写成独立词；同事记得住哪个搜哪个。
  // Claude Code 两条预设按实际承载的模型命名；Claude Desktop 与 Codex 的
  // 「Flexem-Claude」与本键同名共享别名，改名后仍需保留。
  "Flexem-Claude": "flexem fanyi 繁易 公司 fbox360 claude",
  "Flexem-Claude/Gemini/DS":
    "flexem fanyi 繁易 公司 fbox360 claude gemini deepseek ds",
  "Flexem-GPT": "flexem fanyi 繁易 公司 fbox360 gpt",
  "Flexem-GPT/Gemini/DS":
    "flexem fanyi 繁易 公司 fbox360 gpt gemini deepseek ds",
  "Flexem-GPT/Gemini/DS(codex)":
    "flexem fanyi 繁易 公司 fbox360 gpt gemini deepseek ds codex",
};
