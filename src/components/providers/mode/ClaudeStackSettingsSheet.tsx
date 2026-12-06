import { useState } from "react";
import { useTranslation } from "react-i18next";
import { useQueryClient } from "@tanstack/react-query";
import { toast } from "@/lib/toast";
import type { Settings } from "@/types";
import type { ProxyStackSubagentModel } from "@/types/proxy";
import { settingsApi } from "@/lib/api";
import { useSettingsQuery } from "@/lib/query";
import { extractErrorMessage } from "@/utils/errorUtils";
import {
  Sheet,
  SheetBody,
  SheetContent,
  SheetDescription,
  SheetHeader,
  SheetTitle,
} from "@/components/ui/sheet";
import { APP_DISPLAY_NAME } from "@/components/shell/AppGlyph";
import {
  ClaudeStackSubagentFields,
  claudeStackSubagentSettings,
  claudeStackSubagentValue,
} from "./ClaudeStackSubagentFields";

interface ClaudeStackSettingsSheetProps {
  open: boolean;
  onOpenChange: (open: boolean) => void;
  models: ProxyStackSubagentModel[];
}

export function ClaudeStackSettingsSheet({
  open,
  onOpenChange,
  models,
}: ClaudeStackSettingsSheetProps) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const { data: settings } = useSettingsQuery();
  const [saving, setSaving] = useState(false);

  const save = async (patch: Partial<Settings>) => {
    setSaving(true);
    try {
      const current = await settingsApi.get();
      await settingsApi.save({ ...current, ...patch });
    } catch (error) {
      console.error("[ClaudeStackSettingsSheet] Failed to save", error);
      toast.error(
        t("mode.stackSettings.saveFailed", {
          error: extractErrorMessage(error),
        }),
      );
    } finally {
      await queryClient.invalidateQueries({ queryKey: ["settings"] });
      await queryClient.invalidateQueries({
        queryKey: ["providers", "claude", "stack"],
      });
      setSaving(false);
    }
  };

  return (
    <Sheet open={open} onOpenChange={onOpenChange}>
      <SheetContent width={420} closeLabel={t("common.close")}>
        <SheetHeader>
          <SheetTitle>
            {t("mode.stackSettings.title", { defaultValue: "聚合设置" })}
          </SheetTitle>
          <SheetDescription>{APP_DISPLAY_NAME.claude}</SheetDescription>
        </SheetHeader>
        <SheetBody className="space-y-3">
          <p className="text-caption text-fg-2">
            {t("mode.claudeStackSettings.description", {
              defaultValue:
                "配置 Claude Code 聚合模式下的子代理模型与调度策略，保存后立即写入 settings.json。",
            })}
          </p>
          <ClaudeStackSubagentFields
            models={models}
            value={claudeStackSubagentValue(settings)}
            onChange={(value) => void save(claudeStackSubagentSettings(value))}
            disabled={saving}
          />
        </SheetBody>
      </SheetContent>
    </Sheet>
  );
}
