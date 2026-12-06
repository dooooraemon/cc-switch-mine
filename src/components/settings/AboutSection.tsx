import { useCallback, useEffect, useState } from "react";
import {
  CheckCircle2,
  Download,
  ExternalLink,
  Github,
  GraduationCap,
  Info,
  Loader2,
  RefreshCw,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import { useTranslation } from "react-i18next";
import { toast } from "@/lib/toast";
import { getVersion } from "@tauri-apps/api/app";
import { providersApi, settingsApi } from "@/lib/api";
import { useUpdate } from "@/contexts/UpdateContext";
import { Badge } from "@/components/ui/badge";
import { startOnboardingTour } from "@/lib/onboardingTour";
import ccswitchLogo from "@/assets/icons/logo.svg";
import { extractErrorMessage } from "@/utils/errorUtils";
import { Switch } from "@/components/ui/switch";
import { SettingsRow } from "./SettingsLayout";

/** 下载大小：1 KB 以下按字节，1 MB 以下显示整数 KB，其余显示一位小数的 MB。 */
export function formatDownloadSize(bytes: number): string {
  const safe = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
  if (safe < 1024) return `${Math.round(safe)} B`;
  if (safe < 1024 * 1024) return `${Math.round(safe / 1024)} KB`;
  return `${(safe / (1024 * 1024)).toFixed(1)} MB`;
}

/** 下载百分比：total 缺失或非正时返回 null，否则钳制在 0..=100。 */
export function downloadPercent(
  downloaded: number,
  total: number | null | undefined,
): number | null {
  if (!total || total <= 0 || !Number.isFinite(total)) return null;
  const raw = (Math.max(0, downloaded) / total) * 100;
  return Math.min(100, Math.max(0, raw));
}

interface AboutSectionProps {
  isPortable: boolean;
  autoUpdateEnabled?: boolean;
  onAutoSave?: (updates: { autoUpdateEnabled: boolean }) => Promise<boolean>;
}

// 应用自身版本（getVersion，本地毫秒级、无网络）也缓存一份，纯为重挂时免去 loading 闪烁。
let appVersionCache: string | null = null;

/**
 * 设置 → 关于：版本、便携模式、检查更新 / 安装并重启、项目链接。
 * 命令行应用的安装与升级在侧栏「应用」页。
 */
export function AboutSection({
  isPortable,
  autoUpdateEnabled = false,
  onAutoSave,
}: AboutSectionProps) {
  const { t } = useTranslation();
  // 惰性初始化自模块缓存：重挂时首帧即渲染上次的值，避免 loading 闪烁；首次挂载缓存
  // 为空则回退到原始初值（null / loading）。
  const [version, setVersion] = useState<string | null>(() => appVersionCache);
  const [isLoadingVersion, setIsLoadingVersion] = useState(
    () => appVersionCache === null,
  );
  const [isDownloading, setIsDownloading] = useState(false);

  const {
    hasUpdate,
    updateInfo,
    checkUpdate,
    resetDismiss,
    isChecking,
    autoUpdateSupported,
    autoUpdateDownloading,
    readyUpdate,
    downloadProgress,
    clearDownloadProgress,
    refreshAutoUpdate,
    startAutoDownload,
  } = useUpdate();

  const handleAutoUpdateChange = useCallback(
    async (enabled: boolean) => {
      if (!onAutoSave) return;
      const saved = await onAutoSave({ autoUpdateEnabled: enabled });
      if (!saved) return;
      // 关掉即视为不要已下好的包（后端不再报），打开就马上在后台下一次
      await refreshAutoUpdate();
      // 托盘里的「重启并更新」跟着开关出现 / 消失
      providersApi.updateTrayMenu().catch(console.error);
      if (enabled) void startAutoDownload();
    },
    [onAutoSave, refreshAutoUpdate, startAutoDownload],
  );

  useEffect(() => {
    let active = true;
    const loadAppVersion = async () => {
      try {
        const appVersion = await getVersion();
        appVersionCache = appVersion;
        if (active) {
          setVersion(appVersion);
        }
      } catch (error) {
        console.error("[AboutSection] Failed to load app version", error);
        if (active) {
          setVersion(null);
        }
      } finally {
        if (active) {
          setIsLoadingVersion(false);
        }
      }
    };

    void loadAppVersion();
    return () => {
      active = false;
    };
  }, []);

  const handleOpenReleaseNotes = useCallback(async () => {
    try {
      if (updateInfo?.releaseUrl) {
        await settingsApi.openExternal(updateInfo.releaseUrl);
        return;
      }

      const targetVersion = updateInfo?.availableVersion ?? version ?? "";
      const displayVersion = targetVersion.startsWith("v")
        ? targetVersion
        : targetVersion
          ? `v${targetVersion}`
          : "";

      if (!displayVersion) {
        await settingsApi.openExternal(
          "https://github.com/dooooraemon/cc-switch-mine/releases",
        );
        return;
      }

      await settingsApi.openExternal(
        `https://github.com/dooooraemon/cc-switch-mine/releases/tag/${displayVersion}`,
      );
    } catch (error) {
      console.error("[AboutSection] Failed to open release notes", error);
      toast.error(t("settings.openReleaseNotesFailed"));
    }
  }, [t, updateInfo?.availableVersion, updateInfo?.releaseUrl, version]);

  const handleOpenGithub = useCallback(() => {
    void settingsApi.openExternal(
      "https://github.com/dooooraemon/cc-switch-mine",
    );
  }, []);

  const handleCheckUpdate = useCallback(async () => {
    try {
      const available = await checkUpdate();
      if (!available) {
        toast.success(t("settings.upToDate"), { closeButton: true });
      }
    } catch (error) {
      console.error("[AboutSection] Check update failed", error);
      toast.error(t("settings.checkUpdateFailed"), {
        description: extractErrorMessage(error) || undefined,
        closeButton: true,
      });
    }
  }, [checkUpdate, t]);

  const handleInstallUpdate = useCallback(async () => {
    if (isPortable) {
      try {
        await settingsApi.openPortableUpdateDownload(
          updateInfo?.availableVersion ?? "",
        );
      } catch (error) {
        console.error("[AboutSection] Portable update failed", error);
      }
      return;
    }

    setIsDownloading(true);
    try {
      resetDismiss();
      const installed = await settingsApi.installUpdateAndRestart();
      if (!installed) {
        toast.success(t("settings.upToDate"), { closeButton: true });
      }
    } catch (error) {
      console.error("[AboutSection] Update failed", error);
      toast.error(t("settings.updateFailed"), {
        description: extractErrorMessage(error) || undefined,
        closeButton: true,
      });
      try {
        await settingsApi.checkUpdates();
      } catch (fallbackError) {
        console.error(
          "[AboutSection] Failed to open fallback updater",
          fallbackError,
        );
      }
    } finally {
      setIsDownloading(false);
      // 安装命令已返回（失败 / 版本被撤回）：清空进度，不残留假进度条
      clearDownloadProgress();
    }
  }, [
    isPortable,
    resetDismiss,
    clearDownloadProgress,
    t,
    updateInfo?.availableVersion,
  ]);

  const displayVersion = version ?? t("common.unknown");

  // 命中后台已下好的本地包时直接安装，不经过下载：不应显示 0% 的假进度条。
  const installingCached =
    readyUpdate?.version === updateInfo?.availableVersion;
  const showDownloadProgress =
    (isDownloading || autoUpdateDownloading) && !installingCached;
  const percent = downloadProgress
    ? downloadPercent(downloadProgress.downloaded, downloadProgress.total)
    : null;
  const downloadedText = downloadProgress
    ? formatDownloadSize(downloadProgress.downloaded)
    : "";
  const totalText =
    downloadProgress?.total && downloadProgress.total > 0
      ? formatDownloadSize(downloadProgress.total)
      : "";

  return (
    <div className="divide-y divide-border overflow-hidden rounded-panel border border-border bg-surface">
      <div className="flex flex-wrap items-center gap-4 px-5 py-4">
        <img
          src={ccswitchLogo}
          alt=""
          draggable={false}
          className="h-10 w-10 shrink-0 p-1"
        />
        <div className="min-w-0 flex-1">
          <div className="text-title text-fg-1">CC Switch Mine</div>
          <div className="flex flex-wrap items-center gap-2 text-caption text-fg-2">
            {isLoadingVersion ? (
              <Loader2 className="h-3 w-3 animate-spin" />
            ) : (
              <span className="tabular-nums">{`${t("common.version")} v${displayVersion}`}</span>
            )}
            {isPortable && (
              <Badge
                variant="secondary"
                className="gap-1 px-1.5 py-0 text-badge"
              >
                <Info className="h-3 w-3" />
                {t("settings.portableMode")}
              </Badge>
            )}
          </div>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          {hasUpdate && (
            <Button
              type="button"
              variant="solid"
              size="regular"
              onClick={handleInstallUpdate}
              disabled={isChecking || isDownloading}
            >
              {isDownloading ? (
                <>
                  <Loader2 className="h-3.5 w-3.5 animate-spin" />
                  {t("settings.updating")}
                </>
              ) : (
                <>
                  <Download className="h-3.5 w-3.5" />
                  {t("settings.updateTo", {
                    version: updateInfo?.availableVersion ?? "",
                  })}
                </>
              )}
            </Button>
          )}
          <Button
            type="button"
            variant="neutral"
            size="regular"
            onClick={handleCheckUpdate}
            disabled={isChecking || isDownloading}
          >
            {isChecking ? (
              <>
                <RefreshCw className="h-3.5 w-3.5 animate-spin" />
                {t("settings.checking")}
              </>
            ) : (
              <>
                <RefreshCw className="h-3.5 w-3.5" />
                {t("settings.checkForUpdates")}
              </>
            )}
          </Button>
        </div>
      </div>

      {hasUpdate && updateInfo && (
        <div className="space-y-1 px-5 py-4 text-body">
          <p className="font-medium text-fg-1">
            {t("settings.updateAvailable", {
              version: updateInfo.availableVersion,
            })}
          </p>
          {updateInfo.notes && (
            <p className="line-clamp-3 text-fg-2">{updateInfo.notes}</p>
          )}
          {isPortable && (
            <p className="text-fg-2">{t("settings.portableUpdateHint")}</p>
          )}
          {/* 手动更新 / 后台下载的实时进度：确定态显示百分比与已下载/总大小，
              total 缺失时退化为不确定态 + 已下载大小 */}
          {showDownloadProgress && (
            <div
              className="space-y-1.5 pt-1"
              role="progressbar"
              aria-label={t("settings.downloadProgressLabel")}
              aria-valuemin={0}
              aria-valuemax={percent === null ? undefined : 100}
              aria-valuenow={percent === null ? undefined : Math.round(percent)}
            >
              <div className="flex items-center justify-between text-caption text-fg-2">
                <span className="flex items-center gap-1.5">
                  <Download className="h-3.5 w-3.5 shrink-0" />
                  {t("settings.downloadingUpdate")}
                </span>
                {percent !== null && (
                  <span className="tabular-nums">{Math.round(percent)}%</span>
                )}
              </div>
              <div className="h-1.5 w-full overflow-hidden rounded-full bg-muted">
                <div
                  className={
                    percent === null
                      ? "h-full w-1/3 animate-pulse rounded-full bg-primary"
                      : "h-full rounded-full bg-primary transition-all duration-200"
                  }
                  style={
                    percent === null ? undefined : { width: `${percent}%` }
                  }
                />
              </div>
              <p className="text-caption tabular-nums text-fg-2">
                {percent === null
                  ? downloadedText
                    ? t("settings.downloadedBytes", { size: downloadedText })
                    : t("settings.connectingDownloadSource")
                  : t("settings.downloadedOfTotal", {
                      downloaded: downloadedText,
                      total: totalText,
                    })}
              </p>
            </div>
          )}
          {/* 开关开着时说明后台下载到哪一步了，不然看上去和没开一样 */}
          {autoUpdateEnabled && autoUpdateSupported && !isPortable && (
            <>
              {readyUpdate?.version === updateInfo.availableVersion ? (
                <p className="flex items-center gap-1.5 text-fg-2">
                  <CheckCircle2 className="h-3.5 w-3.5 shrink-0 text-success-text" />
                  {t("autoUpdate.downloadedInline")}
                </p>
              ) : autoUpdateDownloading && !showDownloadProgress ? (
                <p className="flex items-center gap-1.5 text-fg-2">
                  <Loader2 className="h-3.5 w-3.5 shrink-0 animate-spin" />
                  {t("autoUpdate.downloadingInline")}
                </p>
              ) : null}
            </>
          )}
        </div>
      )}

      {onAutoSave && (
        // 关于页的其它行是 px-5，这里用 SettingsRow 对齐（SettingsSwitchRow 固定 px-4）
        <SettingsRow
          className="px-5 py-4"
          label={t("autoUpdate.toggle")}
          help={{
            title: t("autoUpdate.toggle"),
            body: t("autoUpdate.toggleHelp"),
          }}
          // 灰掉的开关要写明为什么用不了
          description={
            autoUpdateSupported ? undefined : t("autoUpdate.unsupported")
          }
          control={
            <Switch
              checked={autoUpdateEnabled && autoUpdateSupported}
              disabled={!autoUpdateSupported}
              onCheckedChange={(value) => void handleAutoUpdateChange(value)}
              aria-label={t("autoUpdate.toggle")}
            />
          }
        />
      )}

      <div className="flex flex-wrap items-center gap-2 px-5 py-4">
        <Button
          type="button"
          variant="neutral"
          size="compact"
          onClick={handleOpenGithub}
        >
          <Github className="h-3.5 w-3.5" />
          {t("settings.officialWebsite")}
        </Button>
        <Button
          type="button"
          variant="neutral"
          size="compact"
          onClick={handleOpenReleaseNotes}
        >
          <ExternalLink className="h-3.5 w-3.5" />
          {t("settings.releaseNotes")}
        </Button>
        <Button
          type="button"
          variant="neutral"
          size="compact"
          onClick={startOnboardingTour}
        >
          <GraduationCap className="h-3.5 w-3.5" />
          {t("tutorial.open")}
        </Button>
      </div>
    </div>
  );
}
