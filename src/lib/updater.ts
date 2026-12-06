import { getVersion } from "@tauri-apps/api/app";
import { invoke } from "@tauri-apps/api/core";

export type UpdateChannel = "stable" | "beta";

export interface UpdateInfo {
  currentVersion: string;
  availableVersion: string;
  notes?: string;
  pubDate?: string;
  releaseUrl?: string;
}

interface BackendAppUpdateInfo {
  currentVersion: string;
  availableVersion: string;
  notes?: string | null;
  pubDate?: string | null;
  releaseUrl?: string | null;
}

/** 自动更新在后台下好、等用户确认安装的版本（后端 `app_update::ReadyUpdate`）。 */
export interface ReadyUpdate {
  version: string;
  notes?: string | null;
}

/** 后端 `app_update::AutoUpdateStatus`。 */
export interface AutoUpdateStatus {
  /** 这台机器能不能自动安装（仅 Windows 非便携版支持 MSI 自动安装） */
  supported: boolean;
  /** 自动下载开关是否打开 */
  enabled: boolean;
  downloading: boolean;
  ready: ReadyUpdate | null;
  /** 有应用在用路由服务：重启会切断进行中的请求 */
  routingInUse: boolean;
}

/** 待安装版本变了的事件，载荷是 {@link ReadyUpdate}；null 表示下好的版本被撤回 */
export const UPDATE_READY_EVENT = "app-update-ready";

/** 更新包下载进度事件（手动安装与后台自动下载共用）。 */
export const UPDATE_DOWNLOAD_PROGRESS_EVENT = "update-download-progress";

/** 后端 `app_update::UpdateDownloadProgress`，字节数。 */
export interface UpdateDownloadProgress {
  version?: string;
  downloaded: number;
  /** 上游未返回 Content-Length 时为空 */
  total?: number | null;
}

export interface CheckOptions {
  timeout?: number;
  channel?: UpdateChannel;
}

export async function getCurrentVersion(): Promise<string> {
  try {
    return await getVersion();
  } catch {
    return "";
  }
}

export async function checkForUpdate(
  opts: CheckOptions = {},
): Promise<
  { status: "up-to-date" } | { status: "available"; info: UpdateInfo }
> {
  const [currentVersion, update] = await Promise.all([
    getCurrentVersion(),
    invoke<BackendAppUpdateInfo | null>("check_app_update", {
      timeoutMs: opts.timeout ?? 30000,
    }),
  ]);

  if (!update) {
    return { status: "up-to-date" };
  }

  const info: UpdateInfo = {
    currentVersion: update.currentVersion || currentVersion,
    availableVersion: update.availableVersion ?? "",
    notes: update.notes ?? undefined,
    pubDate: update.pubDate ?? undefined,
    releaseUrl: update.releaseUrl ?? undefined,
  };

  return { status: "available", info };
}
