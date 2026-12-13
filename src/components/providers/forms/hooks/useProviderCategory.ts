import { useState, useEffect } from "react";
import type { ProviderCategory } from "@/types";
import type { AppId } from "@/lib/api";
import {
  resolvePresetById,
  useEffectiveClaudePresets,
  useEffectiveCodexPresets,
  useEffectiveGeminiPresets,
} from "@/lib/presetRegistry";

interface UseProviderCategoryProps {
  appId: AppId;
  selectedPresetId: string | null;
  isEditMode: boolean;
  initialCategory?: ProviderCategory;
}

/**
 * 管理供应商类别状态
 * 根据选择的预设自动更新类别（支持稳定名称键与旧下标格式）
 */
export function useProviderCategory({
  appId,
  selectedPresetId,
  isEditMode,
  initialCategory,
}: UseProviderCategoryProps) {
  const claudePresets = useEffectiveClaudePresets();
  const codexPresets = useEffectiveCodexPresets();
  const geminiPresets = useEffectiveGeminiPresets();
  const [category, setCategory] = useState<ProviderCategory | undefined>(
    // 编辑模式：使用 initialCategory
    isEditMode ? initialCategory : undefined,
  );

  useEffect(() => {
    // 编辑模式：只在初始化时设置，后续不自动更新
    if (isEditMode) {
      setCategory(initialCategory);
      return;
    }

    if (selectedPresetId === "custom") {
      setCategory("custom");
      return;
    }

    if (!selectedPresetId) return;

    if (appId === "codex") {
      const preset = resolvePresetById("codex", codexPresets, selectedPresetId);
      if (preset) {
        setCategory(
          preset.category || (preset.isOfficial ? "official" : undefined),
        );
      }
    } else if (appId === "claude") {
      const preset = resolvePresetById(
        "claude",
        claudePresets,
        selectedPresetId,
      );
      if (preset) {
        setCategory(
          preset.category || (preset.isOfficial ? "official" : undefined),
        );
      }
    } else if (appId === "agy") {
      const preset = resolvePresetById(
        "gemini",
        geminiPresets,
        selectedPresetId,
      );
      if (preset) {
        setCategory(preset.category || undefined);
      }
    }
  }, [
    appId,
    selectedPresetId,
    isEditMode,
    initialCategory,
    claudePresets,
    codexPresets,
    geminiPresets,
  ]);

  return { category, setCategory };
}
