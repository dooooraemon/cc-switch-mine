import type { AppId } from "@/lib/api";
import type { Settings } from "@/types";

/**
 * 能改配置目录的应用，一个应用一行，顺序与 `APP_SPECS` / `APP_IDS` 一致，也就是设置页里的顺序。
 * 设置字段、恢复默认用的主目录子文件夹、输入框占位文案，以及保存时目录变了
 * 要不要把当前供应商重新写进新目录（syncsLive），都只在这里写一次。
 */
export const DIRECTORY_APPS = [
  {
    app: "claude",
    field: "claudeConfigDir",
    defaultFolder: ".claude",
    placeholderKey: "settings.browsePlaceholderClaude",
    syncsLive: true,
  },
  {
    app: "claude-desktop",
    field: "claudeDesktopConfigDir",
    defaultFolder: ".config/Claude-3p/configLibrary",
    placeholderKey: "settings.browsePlaceholderClaudeDesktop",
    syncsLive: true,
  },
  {
    app: "codex",
    field: "codexConfigDir",
    defaultFolder: ".codex",
    placeholderKey: "settings.browsePlaceholderCodex",
    syncsLive: true,
  },
  {
    app: "agy",
    field: "agyConfigDir",
    defaultFolder: ".gemini",
    placeholderKey: "settings.browsePlaceholderAgy",
    syncsLive: true,
  },
  {
    app: "copilot",
    field: "copilotConfigDir",
    defaultFolder: ".copilot",
    placeholderKey: "settings.browsePlaceholderCopilot",
    syncsLive: false,
  },
] as const satisfies readonly {
  app: AppId;
  field: keyof Settings;
  defaultFolder: string;
  placeholderKey: string;
  syncsLive: boolean;
}[];

type DirectoryApp = (typeof DIRECTORY_APPS)[number];
export type DirectoryAppId = DirectoryApp["app"];
export type DirectoryField = DirectoryApp["field"];
export type DirectoryFields = Pick<Settings, DirectoryField>;

/** 全部目录覆盖字段。 */
export const ALL_DIRECTORY_FIELDS: readonly DirectoryField[] =
  DIRECTORY_APPS.map(({ field }) => field);

/** 解析应用在设置中对应的目录覆盖字段。 */
export const directoryFieldForApp = (app: DirectoryAppId): DirectoryField =>
  DIRECTORY_APP[app].field;

// 编译期保证每个 AppId 都在 DIRECTORY_APPS 中有对应条目。
type _AssertAllAppsCovered =
  Exclude<AppId, DirectoryAppId> extends never ? true : never;
const _ALL_APPS_COVERED: _AssertAllAppsCovered = true;
void _ALL_APPS_COVERED;

export const DIRECTORY_APP = Object.fromEntries(
  DIRECTORY_APPS.map((entry) => [entry.app, entry]),
) as Record<DirectoryAppId, DirectoryApp>;

export const sanitizeDir = (value?: string | null): string | undefined => {
  if (!value) return undefined;
  const trimmed = value.trim();
  return trimmed.length > 0 ? trimmed : undefined;
};

/** 每个目录字段去掉首尾空白，空的变成 undefined；键按表的顺序 */
export const sanitizeDirectoryFields = (
  source: Partial<DirectoryFields> | null | undefined,
): DirectoryFields =>
  Object.fromEntries(
    ALL_DIRECTORY_FIELDS.map((field) => [field, sanitizeDir(source?.[field])]),
  ) as DirectoryFields;
