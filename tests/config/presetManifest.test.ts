import { readFileSync } from "node:fs";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { parse as parseToml } from "smol-toml";
import {
  BUILTIN_PRESET_MANIFEST_VERSION,
  SUPPORTED_PRESET_SCHEMA_VERSION,
} from "@/lib/presetRegistry";
import { PRESETS_UPDATED_EVENT } from "@/lib/api/preset-sync";
import claudeKeyFields from "./claudeKeyFields.json";

const repoRoot = path.resolve(__dirname, "../..");
const manifest = JSON.parse(
  readFileSync(path.join(repoRoot, "presets/manifest.json"), "utf8"),
) as Record<string, unknown>;

// 以下常量与 Rust 后端单一事实源逐项镜像，末尾的“frontend/backend manifest
// constants”用例会直接读取 Rust 源文件核对，调整任何一侧都必须同步另一侧。
// 数组定义顺序与 Rust 声明顺序一致，供逐项断言零漂移。
/** 镜像 `preset_sync::MANIFEST_TOP_LEVEL_KEYS`。 */
const MANIFEST_TOP_LEVEL_KEYS = [
  "schemaVersion",
  "manifestVersion",
  "minAppVersion",
  "updatedAt",
  "notes",
  "claude",
  "codex",
  "claudeDesktop",
  "gemini",
  "searchAliases",
  "sortWeights",
  "commonProbeModels",
];
const MANIFEST_TOP_LEVEL_KEY_SET = new Set(MANIFEST_TOP_LEVEL_KEYS);

/** 镜像 `ProviderService::is_sensitive_config_key` 的 `SENSITIVE_SUFFIXES`。 */
const SENSITIVE_SUFFIXES = [
  "_KEY",
  "_API_KEY",
  "_ACCESS_KEY",
  "_ACCESS_KEY_ID",
  "_KEY_ID",
  "_PRIVATE_KEY",
  "_APIKEY",
  "_ACCESSKEY",
  "_SECRETKEY",
  "_APITOKEN",
  "_AUTH_TOKEN",
  "_TOKEN",
  "_PAT",
  "_PWD",
  "_PASS",
  "_PASSPHRASE",
  "_CREDS",
  "_CUSTOM_HEADERS",
];
/** 镜像 `ProviderService::is_sensitive_config_key` 的 `SENSITIVE_EXACT`。 */
const SENSITIVE_EXACT = [
  "APIKEY",
  "API_KEY",
  "TOKEN",
  "SECRET",
  "PASSWORD",
  "CREDENTIALS",
  "HEADERS",
];
/** 镜像 `ProviderService::is_sensitive_config_key` 的 `SENSITIVE_CONTAINS`。 */
const SENSITIVE_CONTAINS = [
  "SECRET",
  "PASSWORD",
  "PASSWD",
  "CREDENTIAL",
  "PRIVATE_KEY",
  "BEARER_TOKEN",
  "COOKIE",
  "AUTHORIZATION",
];
/** 镜像 `preset_sync::MANIFEST_EXTRA_SENSITIVE_KEYS`。 */
const MANIFEST_EXTRA_SENSITIVE_KEYS = [
  "http_headers",
  "env_http_headers",
  "httpheaders",
  "envhttpheaders",
  "custom_headers",
  "customheaders",
  "accesstoken",
  "refreshtoken",
  "idtoken",
  "authtoken",
  "bearertoken",
  "sessiontoken",
  "agent_identity",
  "agentidentity",
];
/** 镜像 `preset_sync::CODEX_ALLOWED_PROVIDER_KEYS`（13 键显式白名单）。 */
const CODEX_ALLOWED_PROVIDER_KEYS = [
  "name",
  "base_url",
  "wire_api",
  "requires_openai_auth",
  "model_catalog_url",
  "capabilities",
  "query_params",
  "request_max_retries",
  "stream_max_retries",
  "stream_idle_timeout_ms",
  "websocket_connect_timeout_ms",
  "supports_websockets",
  "supports_standalone_web_search",
];
const CODEX_ALLOWED_PROVIDER_KEY_SET = new Set(CODEX_ALLOWED_PROVIDER_KEYS);

/** 镜像 `preset_sync::URL_KEYS`。 */
const URL_KEYS = ["websiteUrl", "apiKeyUrl", "modelsUrl", "baseUrl", "baseURL"];
const URL_KEY_SET = new Set(URL_KEYS);

/** 镜像 `preset_sync::CODEX_ALLOWED_TOP_LEVEL_KEYS`。 */
const CODEX_ALLOWED_TOP_LEVEL_KEYS = [
  "model_provider",
  "model",
  "model_reasoning_effort",
  "review_model",
  "model_verbosity",
  "model_context_window",
  "model_auto_compact_token_limit",
  "model_providers",
];
const CODEX_ALLOWED_TOP_LEVEL_KEY_SET = new Set(CODEX_ALLOWED_TOP_LEVEL_KEYS);

const APP_PATCH_KEYS = ["claude", "codex", "claudeDesktop", "gemini"] as const;

/**
 * 清单是否携带任一非空增量内容（应用 upsert / hide，以及别名、排序权重、
 * 探针模型映射）。非空增量要求 manifestVersion 严格高于内置基线，避免
 * 旧版本客户端仲裁时把有效覆盖误判为过期而整份丢弃。
 */
function manifestHasPatchContent(manifest: Record<string, unknown>): boolean {
  const hasEntries = (value: unknown): boolean => {
    if (Array.isArray(value)) return value.length > 0;
    if (value && typeof value === "object") {
      return Object.keys(value as Record<string, unknown>).length > 0;
    }
    return false;
  };
  for (const appKey of APP_PATCH_KEYS) {
    const node = manifest[appKey];
    if (!node || typeof node !== "object" || Array.isArray(node)) continue;
    const patch = node as Record<string, unknown>;
    if (hasEntries(patch.upsert) || hasEntries(patch.hide)) {
      return true;
    }
  }
  return (["searchAliases", "sortWeights", "commonProbeModels"] as const).some(
    (key) => hasEntries(manifest[key]),
  );
}

function asObject(value: unknown, label: string): Record<string, unknown> {
  if (!value || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`${label} 必须是 JSON 对象`);
  }
  return value as Record<string, unknown>;
}

function asArray(value: unknown, label: string): unknown[] {
  if (!Array.isArray(value)) {
    throw new Error(`${label} 必须是数组`);
  }
  return value;
}

function asString(value: unknown, label: string): string {
  if (typeof value !== "string") {
    throw new Error(`${label} 必须是字符串`);
  }
  return value;
}

/**
 * 镜像 Rust `validate_http_url`：返回值 `null` 表示通过，否则为违规原因。
 * 空字符串按 Rust 口径放行（是否仍有可信同源基准由调用方另行判断）。
 */
function httpUrlViolation(url: string): string | null {
  if (!url) return null;
  if (/[\s\u0000-\u001f\u007f]/.test(url)) {
    return "包含不允许的空格或控制字符";
  }
  if (!/^https?:\/\//i.test(url)) {
    return "仅允许 http:// 或 https:// 协议";
  }
  const rest = url.replace(/^https?:\/\//i, "");
  const authority = rest.split(/[/?#]/)[0] ?? "";
  const hostPort = authority.split("@").at(-1) ?? "";
  const host = hostPort.startsWith("[")
    ? hostPort.slice(1).split("]")[0]
    : hostPort.split(":")[0];
  if (!host.trim()) {
    return "缺少主机名";
  }
  return null;
}

function checkHttpUrl(label: string, url: string): void {
  expect(httpUrlViolation(url), `${label} URL 不合法`).toBeNull();
}

/**
 * 镜像 Rust `preset_sync::validate_same_origin_url`：先按 `httpUrlViolation`
 * 校验 `url` 仅允许 http(s) 绝对地址，再要求同项内的基准地址存在且非空；
 * 任一地址无法解析或协议 / 主机 / 端口不一致都视为违规。返回 `null` 表示通过。
 */
function sameOriginUrlViolation(
  label: string,
  url: string,
  baseLabel: string,
  baseUrl: string | null | undefined,
): string | null {
  const violation = httpUrlViolation(url);
  if (violation) {
    return `${label} ${violation}`;
  }
  if (baseUrl === null || baseUrl === undefined || baseUrl.trim() === "") {
    return `${label} 必须与 ${baseLabel} 同源，但 ${baseLabel} 缺失或为空`;
  }
  let parsedUrl: URL;
  let parsedBase: URL;
  try {
    parsedUrl = new URL(url);
  } catch {
    return `${label} 不是合法的绝对 URL，无法校验同源: ${url}`;
  }
  try {
    parsedBase = new URL(baseUrl);
  } catch {
    return `${baseLabel} 不是合法的绝对 URL，无法校验同源: ${baseUrl}`;
  }
  if (parsedUrl.origin !== parsedBase.origin) {
    return `${label} 必须与 ${baseLabel} 同源（协议、主机、端口一致）: ${url} vs ${baseUrl}`;
  }
  return null;
}

/**
 * 镜像 `preset_sync::validate_codex_upsert_item` 的 TOML 校验：
 * 顶层键白名单 + `[model_providers.*]` 13 键显式白名单 + URL 协议与
 * `model_catalog_url` 同源约束。返回违规描述列表，空数组表示通过。
 */
function validateCodexConfigToml(configToml: string, label: string): string[] {
  let config: Record<string, unknown>;
  try {
    config = asObject(parseToml(configToml), label);
  } catch (error) {
    return [
      `${label} 不是合法 TOML: ${error instanceof Error ? error.message : String(error)}`,
    ];
  }

  const offenders: string[] = [];
  for (const key of Object.keys(config)) {
    if (!CODEX_ALLOWED_TOP_LEVEL_KEY_SET.has(key)) {
      offenders.push(`${label} 包含不允许的顶层键: ${key}`);
    }
  }

  const providers = config.model_providers;
  if (providers === undefined) {
    return offenders;
  }
  if (!providers || typeof providers !== "object" || Array.isArray(providers)) {
    offenders.push(`${label}.model_providers 必须是 TOML 表`);
    return offenders;
  }

  for (const [providerId, provider] of Object.entries(
    providers as Record<string, unknown>,
  )) {
    const providerLabel = `${label}.model_providers.${providerId}`;
    if (!provider || typeof provider !== "object" || Array.isArray(provider)) {
      offenders.push(`${providerLabel} 必须是 TOML 表`);
      continue;
    }
    const table = provider as Record<string, unknown>;
    // 显式白名单：白名单外的键（凭据承载键、环境变量取 Key、未来新增键）
    // 无论值是否为空都整份拒绝，与 Rust 的默认拒绝口径一致。
    for (const key of Object.keys(table)) {
      if (!CODEX_ALLOWED_PROVIDER_KEY_SET.has(key)) {
        offenders.push(`${providerLabel} 包含不允许的键: ${key}`);
      }
    }

    let baseUrl: string | null = null;
    let baseUrlInvalid = false;
    if (table.base_url !== undefined) {
      if (typeof table.base_url !== "string") {
        offenders.push(`${providerLabel}.base_url 必须是字符串`);
        baseUrlInvalid = true;
      } else {
        const violation = httpUrlViolation(table.base_url);
        if (violation) {
          offenders.push(`${providerLabel}.base_url ${violation}`);
          baseUrlInvalid = true;
        } else {
          baseUrl = table.base_url;
        }
      }
    }

    if (table.model_catalog_url === undefined || baseUrlInvalid) {
      // base_url 已判违规时 Rust 会提前返回，不再进入目录地址校验。
      continue;
    }
    if (typeof table.model_catalog_url !== "string") {
      offenders.push(`${providerLabel}.model_catalog_url 必须是字符串`);
      continue;
    }
    // Codex 拉取模型目录时会带上该供应商的鉴权，目录地址必须与同表
    // base_url 严格同源，与 Rust `validate_same_origin_url` 同一口径。
    const violation = sameOriginUrlViolation(
      `${providerLabel}.model_catalog_url`,
      table.model_catalog_url,
      `${providerLabel}.base_url`,
      baseUrl,
    );
    if (violation) {
      offenders.push(violation);
    }
  }
  return offenders;
}

/**
 * Claude `settingsConfig.env` 键白名单：镜像 Rust
 * `live::floor::claude_floor_env` / `claude_exclusive_env`，具体键表由
 * `claudeKeyFields.json` 承载（`tests/config/claudePresetKeyFields.test.ts`
 * 负责与 Rust 源文件核对）。
 */
function isClaudeEnvAllowedKey(key: string): boolean {
  return (
    claudeKeyFields.envPrefixes.some((prefix) => key.startsWith(prefix)) ||
    claudeKeyFields.protocolSelectors.includes(key) ||
    claudeKeyFields.envKeys.includes(key) ||
    (key.startsWith(claudeKeyFields.envSkipAuth.prefix) &&
      key.endsWith(claudeKeyFields.envSkipAuth.suffix)) ||
    claudeKeyFields.exclusiveEnv.includes(key)
  );
}

/**
 * 镜像 `preset_sync::validate_claude_upsert_item`：`settingsConfig` 顶层只允许
 * `env`、env 键必须在白名单内、`ANTHROPIC_BASE_URL` 必须是 http(s) 字符串；
 * 非空 `modelsUrl` 还须与同项 `ANTHROPIC_BASE_URL` 严格同源（基准缺失、为空
 * 或任一地址不可解析都整份拒绝），`stackModels[].model` 必须是非空字符串。
 * 返回违规描述列表，空数组表示通过。
 */
function validateClaudeUpsertItem(
  preset: Record<string, unknown>,
  label: string,
): string[] {
  const offenders: string[] = [];
  const settingsValue = preset.settingsConfig;
  if (
    !settingsValue ||
    typeof settingsValue !== "object" ||
    Array.isArray(settingsValue)
  ) {
    offenders.push(`${label}.settingsConfig 必须是 JSON 对象`);
    return offenders;
  }
  const settings = settingsValue as Record<string, unknown>;
  if (Object.keys(settings).length !== 1 || !("env" in settings)) {
    offenders.push(`${label}.settingsConfig 顶层只允许 env 键`);
  }
  const envValue = settings.env;
  if (!envValue || typeof envValue !== "object" || Array.isArray(envValue)) {
    offenders.push(`${label}.settingsConfig.env 必须是 JSON 对象`);
    return offenders;
  }

  const anthropicBaseUrlLabel = `${label}.settingsConfig.env.ANTHROPIC_BASE_URL`;
  let anthropicBaseUrl: string | null = null;
  for (const [key, value] of Object.entries(
    envValue as Record<string, unknown>,
  )) {
    if (!isClaudeEnvAllowedKey(key)) {
      offenders.push(`${label}.settingsConfig.env 包含非白名单键: ${key}`);
    }
    if (key !== "ANTHROPIC_BASE_URL") {
      continue;
    }
    if (typeof value !== "string") {
      offenders.push(`${anthropicBaseUrlLabel} 必须是字符串`);
      continue;
    }
    const violation = httpUrlViolation(value);
    if (violation) {
      offenders.push(`${anthropicBaseUrlLabel} ${violation}`);
    } else if (value !== "") {
      anthropicBaseUrl = value;
    }
  }

  // 模型列表地址会带上同项 API Key 发起请求：必须与 ANTHROPIC_BASE_URL
  // 严格同源；缺失、`null` 表示不提供该字段，放行。
  if (preset.modelsUrl !== undefined && preset.modelsUrl !== null) {
    if (typeof preset.modelsUrl !== "string") {
      offenders.push(`${label}.modelsUrl 必须是字符串`);
    } else {
      const violation = sameOriginUrlViolation(
        `${label}.modelsUrl`,
        preset.modelsUrl,
        anthropicBaseUrlLabel,
        anthropicBaseUrl,
      );
      if (violation) {
        offenders.push(violation);
      }
    }
  }

  if (preset.stackModels !== undefined) {
    if (!Array.isArray(preset.stackModels)) {
      offenders.push(`${label}.stackModels 必须是数组`);
    } else {
      preset.stackModels.forEach((model, index) => {
        if (!model || typeof model !== "object" || Array.isArray(model)) {
          offenders.push(`${label}.stackModels[${index}] 必须是 JSON 对象`);
          return;
        }
        const modelName = (model as Record<string, unknown>).model;
        if (typeof modelName !== "string" || modelName.trim() === "") {
          offenders.push(
            `${label}.stackModels[${index}].model 必须是非空字符串`,
          );
        }
      });
    }
  }
  return offenders;
}

/** Rust `str::to_ascii_uppercase` 的等价实现。 */
function asciiUpperCase(value: string): string {
  return value.replace(/[a-z]/g, (char) => char.toUpperCase());
}

/** Rust `str::eq_ignore_ascii_case` 的等价实现。 */
function eqIgnoreAsciiCase(left: string, right: string): boolean {
  return asciiUpperCase(left) === asciiUpperCase(right);
}

/** 镜像 `ProviderService::is_sensitive_config_key`：故意从严，模式匹配整类键名。 */
function isSensitiveConfigKey(key: string): boolean {
  const upper = asciiUpperCase(key);
  return (
    SENSITIVE_EXACT.includes(upper) ||
    SENSITIVE_SUFFIXES.some((suffix) => upper.endsWith(suffix)) ||
    SENSITIVE_CONTAINS.some((part) => upper.includes(part))
  );
}

/** 镜像 `preset_sync::is_manifest_credential_key`。 */
function isManifestCredentialKey(key: string): boolean {
  return (
    isSensitiveConfigKey(key) ||
    MANIFEST_EXTRA_SENSITIVE_KEYS.some((candidate) =>
      eqIgnoreAsciiCase(key, candidate),
    )
  );
}

/** 递归扫描整棵 JSON 树：禁止脚本字段；凭据字段只允许缺失、null 或空字符串。 */
function collectForbiddenJsonFields(
  value: unknown,
  pathLabel: string,
  offenders: string[],
): void {
  if (Array.isArray(value)) {
    value.forEach((item, index) =>
      collectForbiddenJsonFields(item, `${pathLabel}[${index}]`, offenders),
    );
    return;
  }
  if (value && typeof value === "object") {
    for (const [key, child] of Object.entries(value)) {
      const childPath = `${pathLabel}.${key}`;
      if (
        eqIgnoreAsciiCase(key, "usage_script") ||
        eqIgnoreAsciiCase(key, "usageScript")
      ) {
        offenders.push(`${childPath} 禁止脚本字段`);
      }
      // 纯空白字符串同样视为非空凭据（与 Rust 的 `is_empty` 口径一致）。
      if (isManifestCredentialKey(key) && child !== null && child !== "") {
        offenders.push(`${childPath} 包含非空凭据`);
      }
      collectForbiddenJsonFields(child, childPath, offenders);
    }
  }
}

/** 镜像 `preset_sync::scan_forbidden_toml_table`：任意层级的凭据键只允许空字符串。 */
function collectForbiddenTomlFields(
  value: unknown,
  pathLabel: string,
  offenders: string[],
): void {
  if (Array.isArray(value)) {
    value.forEach((item, index) =>
      collectForbiddenTomlFields(item, `${pathLabel}[${index}]`, offenders),
    );
    return;
  }
  if (value && typeof value === "object") {
    for (const [key, child] of Object.entries(value)) {
      const childPath = `${pathLabel}.${key}`;
      if (isManifestCredentialKey(key) && child !== "") {
        offenders.push(`${childPath} 包含非空凭据`);
      }
      collectForbiddenTomlFields(child, childPath, offenders);
    }
  }
}

/** Rust `codex_auth_has_credential_login_material` 的“有内容”判定。 */
function authValuePresent(value: unknown): boolean {
  if (value === null || value === undefined) return false;
  if (typeof value === "string") return value.trim() !== "";
  if (Array.isArray(value)) return value.length > 0;
  if (typeof value === "object") return Object.keys(value).length > 0;
  return true;
}

/** 镜像 `codex_config::codex_auth_has_credential_login_material`。 */
function codexAuthHasCredentialLoginMaterial(
  auth: Record<string, unknown>,
): boolean {
  if (
    ["personal_access_token", "agent_identity", "bedrock_api_key"].some((key) =>
      authValuePresent(auth[key]),
    )
  ) {
    return true;
  }
  const tokens = auth.tokens;
  if (tokens && typeof tokens === "object" && !Array.isArray(tokens)) {
    const tokenTable = tokens as Record<string, unknown>;
    return ["id_token", "access_token", "refresh_token"].some((key) =>
      authValuePresent(tokenTable[key]),
    );
  }
  return false;
}

/** 逐段数值比较点分版本，镜像 Rust `compare_dot_version`；无效版本返回 null。 */
function compareDotVersion(left: string, right: string): number | null {
  const parse = (version: string): number[] | null => {
    const trimmed = version.trim();
    if (!trimmed) return null;
    const segments: number[] = [];
    for (const segment of trimmed.split(".")) {
      if (segment === "" || !/^\d+$/.test(segment)) return null;
      const parsed = Number(segment);
      if (!Number.isSafeInteger(parsed)) return null;
      segments.push(parsed);
    }
    return segments;
  };
  const leftSegments = parse(left);
  const rightSegments = parse(right);
  if (!leftSegments || !rightSegments) return null;
  const length = Math.max(leftSegments.length, rightSegments.length);
  for (let index = 0; index < length; index += 1) {
    const leftValue = leftSegments[index] ?? 0;
    const rightValue = rightSegments[index] ?? 0;
    if (leftValue !== rightValue) {
      return leftValue > rightValue ? 1 : -1;
    }
  }
  return 0;
}

function collectUrls(value: unknown, pathLabel: string, found: string[]): void {
  if (Array.isArray(value)) {
    value.forEach((item, index) =>
      collectUrls(item, `${pathLabel}[${index}]`, found),
    );
    return;
  }
  if (value && typeof value === "object") {
    for (const [key, child] of Object.entries(value)) {
      const childPath = `${pathLabel}.${key}`;
      if (URL_KEY_SET.has(key)) {
        if (typeof child === "string") {
          found.push(`${childPath}:${child}`);
        } else if (child !== null) {
          found.push(`${childPath}:<not-a-string>`);
        }
      }
      if (key === "endpointCandidates") {
        for (const candidate of asArray(child, childPath)) {
          found.push(`${childPath}:${asString(candidate, `${childPath}[]`)}`);
        }
      }
      collectUrls(child, childPath, found);
    }
  }
}

function appUpsertItems(appKey: string): Record<string, unknown>[] {
  const node = manifest[appKey];
  if (node === undefined) return [];
  const patch = asObject(node, appKey);
  const upsert = patch.upsert;
  if (upsert === undefined) return [];
  return asArray(upsert, `${appKey}.upsert`).map((item, index) =>
    asObject(item, `${appKey}.upsert[${index}]`),
  );
}

/** 从 Rust 源文件提取指定 `&[&str]` 常量里的字符串字面量。 */
function rustStringArray(source: string, constantName: string): string[] {
  const pattern = new RegExp(
    `const ${constantName}[^=]*=\\s*&\\[([\\s\\S]*?)\\];`,
  );
  const match = source.match(pattern);
  if (!match) {
    throw new Error(`Rust 源文件缺少常量: ${constantName}`);
  }
  return [...match[1].matchAll(/"([^"]+)"/g)].map((item) => item[1]);
}

describe("presets/manifest.json schema", () => {
  it("uses the supported schema and a manifest version not below the builtin baseline", () => {
    expect(manifest.schemaVersion).toBe(SUPPORTED_PRESET_SCHEMA_VERSION);
    const version = asString(manifest.manifestVersion, "manifestVersion");
    expect(version).toMatch(/^\d+(?:\.\d+)+$/);
    const comparison = compareDotVersion(
      version,
      BUILTIN_PRESET_MANIFEST_VERSION,
    );
    if (comparison === null) {
      throw new Error(`manifestVersion 必须是点分数字版本: ${version}`);
    }
    // 允许与内置基线相等（初始基线），也允许后续热更新递增版本并填写增量内容。
    expect(
      comparison,
      `仓库清单版本 ${version} 不得低于内置基线 ${BUILTIN_PRESET_MANIFEST_VERSION}`,
    ).toBeGreaterThanOrEqual(0);
    // 携带任何非空增量内容时必须严格递增版本，防止“忘了改版本号”的清单
    // 被旧内置基线客户端按过期内容丢弃。
    if (manifestHasPatchContent(manifest)) {
      expect(
        comparison,
        `清单含非空增量内容，版本 ${version} 必须高于内置基线 ${BUILTIN_PRESET_MANIFEST_VERSION}`,
      ).toBeGreaterThan(0);
    }
  });

  it("only carries allowed top-level keys", () => {
    expect(
      Object.keys(manifest).filter(
        (key) => !MANIFEST_TOP_LEVEL_KEY_SET.has(key),
      ),
    ).toEqual([]);
  });

  it("keeps minAppVersion and updatedAt well-formed when present", () => {
    if (manifest.minAppVersion !== undefined) {
      const minAppVersion = asString(manifest.minAppVersion, "minAppVersion");
      expect(minAppVersion).toMatch(/^\d+(?:\.\d+){1,3}$/);
    }
    if (manifest.updatedAt !== undefined) {
      expect(typeof manifest.updatedAt).toBe("string");
      expect(Number.isNaN(Date.parse(manifest.updatedAt as string))).toBe(
        false,
      );
    }
    if (manifest.notes !== undefined) {
      expect(typeof manifest.notes).toBe("string");
    }
  });

  it("validates every app patch shape", () => {
    for (const appKey of APP_PATCH_KEYS) {
      const node = manifest[appKey];
      if (node === undefined) continue;
      const patch = asObject(node, appKey);
      expect(
        Object.keys(patch).filter((key) => key !== "upsert" && key !== "hide"),
        `${appKey} 只允许 upsert / hide`,
      ).toEqual([]);
      if (patch.upsert !== undefined) {
        const names = new Set<string>();
        asArray(patch.upsert, `${appKey}.upsert`).forEach((item, index) => {
          const preset = asObject(item, `${appKey}.upsert[${index}]`);
          const name = asString(
            preset.name,
            `${appKey}.upsert[${index}].name`,
          ).trim();
          expect(name, `${appKey}.upsert[${index}].name 不能为空`).not.toBe("");
          expect(names.has(name), `${appKey}.upsert 名称重复: ${name}`).toBe(
            false,
          );
          names.add(name);
        });
      }
      if (patch.hide !== undefined) {
        asArray(patch.hide, `${appKey}.hide`).forEach((name, index) => {
          expect(asString(name, `${appKey}.hide[${index}]`).trim()).not.toBe(
            "",
          );
        });
      }
    }
  });

  it("rejects non-empty credentials and executable usage scripts", () => {
    const offenders: string[] = [];
    collectForbiddenJsonFields(manifest, "$", offenders);
    expect(offenders).toEqual([]);
  });

  it("only allows http(s) URLs", () => {
    const found: string[] = [];
    collectUrls(manifest, "$", found);
    for (const entry of found) {
      const separator = entry.indexOf(":");
      const label = entry.slice(0, separator);
      const url = entry.slice(separator + 1);
      checkHttpUrl(label, url);
    }
  });

  it("keeps searchAliases, sortWeights and commonProbeModels well-formed", () => {
    if (manifest.searchAliases !== undefined) {
      const aliases = asObject(manifest.searchAliases, "searchAliases");
      for (const [key, value] of Object.entries(aliases)) {
        expect(key.trim()).not.toBe("");
        expect(typeof value).toBe("string");
      }
    }
    if (manifest.sortWeights !== undefined) {
      const weights = asObject(manifest.sortWeights, "sortWeights");
      for (const [key, value] of Object.entries(weights)) {
        expect(key.trim()).not.toBe("");
        expect(Number.isInteger(value)).toBe(true);
      }
    }
    if (manifest.commonProbeModels !== undefined) {
      const groups = asObject(manifest.commonProbeModels, "commonProbeModels");
      for (const [group, models] of Object.entries(groups)) {
        expect(group.trim()).not.toBe("");
        for (const model of asArray(models, `commonProbeModels.${group}`)) {
          expect(
            asString(model, `commonProbeModels.${group}[]`).trim(),
          ).not.toBe("");
        }
      }
    }
  });
});

describe("manifest credential key rules", () => {
  it("blocks credential carriers without misflagging normal config keys", () => {
    for (const key of [
      "ANTHROPIC_CUSTOM_HEADERS",
      "AWS_SESSION_TOKEN",
      "GEMINI_CLI_CUSTOM_HEADERS",
      "http_headers",
    ]) {
      expect(isManifestCredentialKey(key), key).toBe(true);
    }
    for (const key of [
      "CLAUDE_CODE_MAX_OUTPUT_TOKENS",
      "nameKey",
      "apiKeyUrl",
    ]) {
      expect(isManifestCredentialKey(key), key).toBe(false);
    }
  });

  it("allows null and exactly empty strings but rejects whitespace", () => {
    const allowed = (value: unknown) => {
      const offenders: string[] = [];
      collectForbiddenJsonFields(
        { ANTHROPIC_AUTH_TOKEN: value },
        "$",
        offenders,
      );
      return offenders.length === 0;
    };
    expect(allowed(null)).toBe(true);
    expect(allowed("")).toBe(true);
    expect(allowed("   ")).toBe(false);
    expect(allowed("sk-live")).toBe(false);
    expect(allowed(0)).toBe(false);
  });

  it("mirrors Codex auth login material detection", () => {
    expect(
      codexAuthHasCredentialLoginMaterial({
        tokens: { access_token: "access" },
      }),
    ).toBe(true);
    expect(
      codexAuthHasCredentialLoginMaterial({ personal_access_token: "pat" }),
    ).toBe(true);
    expect(
      codexAuthHasCredentialLoginMaterial({ tokens: { account_id: "meta" } }),
    ).toBe(false);
    expect(
      codexAuthHasCredentialLoginMaterial({ OPENAI_API_KEY: "sk-x" }),
    ).toBe(false);
  });

  it("rejects non-empty TOML credentials at any depth but allows empty strings", () => {
    const offenders: string[] = [];
    collectForbiddenTomlFields(
      parseToml(
        'model = "gpt-5"\n\n[model_providers.custom]\napi_key = "sk-live"\n',
      ),
      "$",
      offenders,
    );
    expect(offenders).toHaveLength(1);

    const allowed: string[] = [];
    collectForbiddenTomlFields(
      parseToml(
        'model = "gpt-5"\n\n[model_providers.custom]\napi_key = ""\nexperimental_bearer_token = ""\n',
      ),
      "$",
      allowed,
    );
    expect(allowed).toEqual([]);
  });
});

describe("Claude preset security whitelist", () => {
  it("keeps settingsConfig top level to env and env keys inside the whitelist", () => {
    for (const preset of appUpsertItems("claude")) {
      const name = asString(preset.name, "claude.upsert[].name");
      expect(
        validateClaudeUpsertItem(preset, `claude.${name}`),
        `claude.${name} 安全校验失败`,
      ).toEqual([]);
    }
  });
});

describe("Claude modelsUrl same-origin validation", () => {
  const claudePreset = (
    modelsUrl: unknown,
    env: Record<string, unknown>,
  ): Record<string, unknown> => ({
    name: "Test Claude",
    ...(modelsUrl === undefined ? {} : { modelsUrl }),
    settingsConfig: { env },
  });
  const sameOriginViolations = (baseUrl: string, modelsUrl: string): string[] =>
    validateClaudeUpsertItem(
      claudePreset(modelsUrl, { ANTHROPIC_BASE_URL: baseUrl }),
      "claude.test",
    );

  it("accepts a same-origin modelsUrl", () => {
    for (const [baseUrl, modelsUrl] of [
      // 路径不同不影响同源。
      ["https://api.example.com/v1", "https://api.example.com/v1/models"],
      // 默认端口与显式默认端口视为同一端口。
      ["https://api.example.com/v1", "https://api.example.com:443/models"],
      ["http://127.0.0.1:8787/v1", "http://127.0.0.1:8787/models"],
    ]) {
      expect(
        sameOriginViolations(baseUrl, modelsUrl),
        `${baseUrl} vs ${modelsUrl}`,
      ).toEqual([]);
    }
  });

  it("rejects modelsUrl across domain, port or protocol", () => {
    for (const [baseUrl, modelsUrl] of [
      // 跨域名。
      ["https://api.example.com/v1", "https://models.example.net/v1/models"],
      // 跨端口（显式非默认端口）。
      ["https://api.example.com:8443/v1", "https://api.example.com/v1/models"],
      // 跨协议（http vs https）。
      ["https://api.example.com/v1", "http://api.example.com/v1/models"],
      // 默认端口与显式非默认端口。
      ["https://api.example.com/v1", "https://api.example.com:8443/v1/models"],
    ]) {
      expect(
        sameOriginViolations(baseUrl, modelsUrl).some((item) =>
          item.includes("同源"),
        ),
        `${baseUrl} vs ${modelsUrl}`,
      ).toBe(true);
    }
  });

  it("rejects modelsUrl when ANTHROPIC_BASE_URL is missing or empty", () => {
    for (const env of [{}, { ANTHROPIC_BASE_URL: "" }]) {
      const offenders = validateClaudeUpsertItem(
        claudePreset("https://api.example.com/v1/models", env),
        "claude.test",
      );
      expect(
        offenders.some(
          (item) => item.includes("同源") && item.includes("缺失或为空"),
        ),
        JSON.stringify(env),
      ).toBe(true);
    }
  });

  it("allows a null or missing modelsUrl", () => {
    for (const modelsUrl of [null, undefined]) {
      expect(
        validateClaudeUpsertItem(
          claudePreset(modelsUrl, {
            ANTHROPIC_BASE_URL: "https://api.example.com/v1",
          }),
          "claude.test",
        ),
        String(modelsUrl),
      ).toEqual([]);
    }
    // `null` 即使没有 ANTHROPIC_BASE_URL 也放行：Rust 侧跳过整个 modelsUrl 校验。
    expect(
      validateClaudeUpsertItem(claudePreset(null, {}), "claude.test"),
    ).toEqual([]);
  });

  it("rejects non-string or non-http(s) modelsUrl values", () => {
    const nonString = validateClaudeUpsertItem(
      claudePreset(42, { ANTHROPIC_BASE_URL: "https://api.example.com/v1" }),
      "claude.test",
    );
    expect(
      nonString.some(
        (item) => item.includes("modelsUrl") && item.includes("字符串"),
      ),
      nonString.join("; "),
    ).toBe(true);

    for (const modelsUrl of ["file:///etc/passwd", "javascript:alert(1)"]) {
      const offenders = sameOriginViolations(
        "https://api.example.com/v1",
        modelsUrl,
      );
      expect(
        offenders.some((item) => item.includes("协议")),
        `${modelsUrl}: ${offenders.join("; ")}`,
      ).toBe(true);
    }
  });
});

describe("Codex preset security whitelist", () => {
  function assertCodexAuthSafe(auth: unknown, label: string): void {
    const table = asObject(auth, `${label} 必须是对象`);
    expect(
      codexAuthHasCredentialLoginMaterial(table),
      `${label} 不得包含登录凭据`,
    ).toBe(false);
    expect(
      Object.keys(table).filter((key) => key !== "OPENAI_API_KEY"),
      `${label} 只允许 OPENAI_API_KEY 空值`,
    ).toEqual([]);
    if ("OPENAI_API_KEY" in table) {
      const value = table.OPENAI_API_KEY;
      expect(
        value === null || value === "",
        `${label}.OPENAI_API_KEY 仅允许 null 或空字符串`,
      ).toBe(true);
    }
  }

  it("keeps auth empty, provider tables allowlisted and catalog URLs same-origin", () => {
    for (const preset of appUpsertItems("codex")) {
      const name = asString(preset.name, "codex.upsert[].name");
      assertCodexAuthSafe(preset.auth, `codex.${name}.auth`);
      const configText = asString(preset.config, `codex.${name}.config`);
      expect(
        validateCodexConfigToml(configText, `codex.${name}.config`),
        `codex.${name}.config 顶层 / model_providers 白名单或 URL 校验失败`,
      ).toEqual([]);
      const offenders: string[] = [];
      collectForbiddenTomlFields(
        parseToml(configText),
        `codex.${name}.config`,
        offenders,
      );
      expect(offenders, `codex.${name}.config 凭据字段`).toEqual([]);
    }
  });
});

describe("Codex config TOML security validation", () => {
  const configWithProviderValues = (extra: string): string =>
    `model = "gpt-5"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "https://api.example.com/v1"\n${extra}`;

  it("rejects provider keys outside the explicit allowlist regardless of value", () => {
    for (const key of [
      "http_headers",
      "auth",
      "experimental_bearer_token",
      "custom_unknown_key",
    ]) {
      for (const value of ['"placeholder"', '""', "{}"]) {
        const offenders = validateCodexConfigToml(
          configWithProviderValues(`${key} = ${value}\n`),
          "codex.config",
        );
        expect(
          offenders.some((item) => item.includes("不允许的键")),
          `${key} = ${value}: ${offenders.join("; ")}`,
        ).toBe(true);
      }
    }
  });

  it("rejects model_catalog_url that is not same-origin with base_url", () => {
    for (const catalogUrl of [
      // 跨域名。
      "https://catalog.example.net/models.json",
      // 跨协议。
      "http://api.example.com/models.json",
      // 跨端口。
      "https://api.example.com:8443/models.json",
    ]) {
      const offenders = validateCodexConfigToml(
        configWithProviderValues(`model_catalog_url = "${catalogUrl}"\n`),
        "codex.config",
      );
      expect(
        offenders.some((item) => item.includes("同源")),
        `${catalogUrl}: ${offenders.join("; ")}`,
      ).toBe(true);
    }
  });

  it("rejects model_catalog_url without a valid base_url", () => {
    const withoutBaseUrl =
      'model = "gpt-5"\n\n[model_providers.custom]\nname = "custom"\nmodel_catalog_url = "https://api.example.com/models.json"\n';
    const offenders = validateCodexConfigToml(withoutBaseUrl, "codex.config");
    expect(
      offenders.some(
        (item) => item.includes("同源") && item.includes("缺失或为空"),
      ),
      offenders.join("; "),
    ).toBe(true);
  });

  it("rejects non-http(s) protocols for provider URLs", () => {
    for (const value of ["file:///etc/passwd", "javascript:alert(1)"]) {
      const baseUrlOffenders = validateCodexConfigToml(
        `model = "gpt-5"\n\n[model_providers.custom]\nname = "custom"\nbase_url = "${value}"\n`,
        "codex.config",
      );
      expect(
        baseUrlOffenders.some((item) => item.includes("协议")),
        `base_url ${value}: ${baseUrlOffenders.join("; ")}`,
      ).toBe(true);

      const catalogOffenders = validateCodexConfigToml(
        configWithProviderValues(`model_catalog_url = "${value}"\n`),
        "codex.config",
      );
      expect(
        catalogOffenders.some((item) => item.includes("协议")),
        `model_catalog_url ${value}: ${catalogOffenders.join("; ")}`,
      ).toBe(true);
    }
  });

  it("accepts a same-origin model_catalog_url", () => {
    const offenders = validateCodexConfigToml(
      configWithProviderValues(
        'model_catalog_url = "https://api.example.com/models.json"\n',
      ),
      "codex.config",
    );
    expect(offenders).toEqual([]);
  });
});

describe("Claude Desktop and Gemini preset validation", () => {
  it("validates Claude Desktop patch items", () => {
    for (const preset of appUpsertItems("claudeDesktop")) {
      const name = asString(preset.name, "claudeDesktop.upsert[].name");
      expect(["direct", "proxy"]).toContain(
        asString(preset.mode, `claudeDesktop.${name}.mode`),
      );
      if (preset.baseUrl !== undefined) {
        checkHttpUrl(
          `claudeDesktop.${name}.baseUrl`,
          asString(preset.baseUrl, "baseUrl"),
        );
      }
      if (preset.modelRoutes !== undefined) {
        asArray(
          preset.modelRoutes,
          `claudeDesktop.${name}.modelRoutes`,
        ).forEach((route, index) => {
          const row = asObject(
            route,
            `claudeDesktop.${name}.modelRoutes[${index}]`,
          );
          for (const key of ["routeId", "upstreamModel"]) {
            expect(
              asString(
                row[key],
                `claudeDesktop.${name}.modelRoutes[${index}].${key}`,
              ).trim(),
            ).not.toBe("");
          }
        });
      }
    }
  });

  it("validates Gemini patch items", () => {
    for (const preset of appUpsertItems("gemini")) {
      const name = asString(preset.name, "gemini.upsert[].name");
      const settings = asObject(
        preset.settingsConfig,
        `gemini.${name}.settingsConfig`,
      );
      if (Object.keys(settings).length === 0) continue;
      expect(Object.keys(settings), `gemini.${name} 非空时仅允许 env`).toEqual([
        "env",
      ]);
      const env = asObject(settings.env, `gemini.${name}.env`);
      if (env.GOOGLE_GEMINI_BASE_URL !== undefined) {
        checkHttpUrl(
          `gemini.${name}.env.GOOGLE_GEMINI_BASE_URL`,
          asString(env.GOOGLE_GEMINI_BASE_URL, "GOOGLE_GEMINI_BASE_URL"),
        );
      }
    }
  });
});

describe("frontend/backend manifest constants", () => {
  const presetSyncSource = readFileSync(
    path.join(repoRoot, "src-tauri/src/services/preset_sync.rs"),
    "utf8",
  );
  const providerSource = readFileSync(
    path.join(repoRoot, "src-tauri/src/services/provider/mod.rs"),
    "utf8",
  );
  const codexLinkSource = readFileSync(
    path.join(repoRoot, "src-tauri/src/deeplink/codex_link.rs"),
    "utf8",
  );

  it("matches the Rust service constants exactly", () => {
    expect(presetSyncSource).toContain(
      `BUILTIN_PRESET_MANIFEST_VERSION: &str = "${BUILTIN_PRESET_MANIFEST_VERSION}"`,
    );
    expect(presetSyncSource).toContain(
      `SUPPORTED_PRESET_SCHEMA_VERSION: u32 = ${SUPPORTED_PRESET_SCHEMA_VERSION}`,
    );
    expect(presetSyncSource).toContain(
      `PRESETS_UPDATED_EVENT: &str = "${PRESETS_UPDATED_EVENT}"`,
    );
  });

  it("delegates to the single-source credential helpers", () => {
    expect(presetSyncSource).toContain(
      "ProviderService::is_sensitive_config_key",
    );
    expect(presetSyncSource).toContain(
      "codex_auth_has_credential_login_material",
    );
  });

  it("mirrors the Rust credential rule tables exactly", () => {
    expect(rustStringArray(providerSource, "SENSITIVE_SUFFIXES")).toEqual(
      SENSITIVE_SUFFIXES,
    );
    expect(rustStringArray(providerSource, "SENSITIVE_EXACT")).toEqual(
      SENSITIVE_EXACT,
    );
    expect(rustStringArray(providerSource, "SENSITIVE_CONTAINS")).toEqual(
      SENSITIVE_CONTAINS,
    );
    expect(
      rustStringArray(presetSyncSource, "MANIFEST_EXTRA_SENSITIVE_KEYS"),
    ).toEqual(MANIFEST_EXTRA_SENSITIVE_KEYS);
  });

  it("mirrors the Rust manifest and Codex whitelist tables exactly", () => {
    expect(
      rustStringArray(presetSyncSource, "MANIFEST_TOP_LEVEL_KEYS"),
    ).toEqual(MANIFEST_TOP_LEVEL_KEYS);
    expect(rustStringArray(presetSyncSource, "URL_KEYS")).toEqual(URL_KEYS);
    expect(
      rustStringArray(presetSyncSource, "CODEX_ALLOWED_TOP_LEVEL_KEYS"),
    ).toEqual(CODEX_ALLOWED_TOP_LEVEL_KEYS);
    expect(
      rustStringArray(presetSyncSource, "CODEX_ALLOWED_PROVIDER_KEYS"),
    ).toEqual(CODEX_ALLOWED_PROVIDER_KEYS);
  });

  it("mirrors deeplink::codex_link::TABLE_KEYS minus credential carriers", () => {
    const tableKeys = rustStringArray(codexLinkSource, "TABLE_KEYS");
    // 链接导入白名单与远端清单白名单同源，仅剔除凭据/请求头承载键。
    expect(CODEX_ALLOWED_PROVIDER_KEYS).toEqual(
      tableKeys.filter(
        (key) => key !== "experimental_bearer_token" && key !== "http_headers",
      ),
    );
  });
});
