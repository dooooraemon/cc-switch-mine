import { useMemo, useState } from "react";
import { useTranslation } from "react-i18next";
import { RefreshCw } from "lucide-react";
import { Button } from "@/components/ui/button";
import { DialogDescription, DialogTitle } from "@/components/ui/dialog";
import { SearchField } from "@/components/ui/search-field";
import { CHECKBOX_CLASS, V7Dialog } from "@/components/mcp/formBits";
import {
  getPresetDisplayName,
  type PresetEntry,
} from "./ProviderPresetSelector";
import {
  DEFAULT_PRESET_APPLY_FIELDS,
  type PresetApplyFields,
} from "./helpers/applyPresetToDraft";
import { cn } from "@/lib/utils";
import {
  useEffectivePresetMeta,
  useEffectiveSearchAliases,
  useRefreshRemotePresets,
} from "@/lib/presetRegistry";

interface ApplyPresetToEditDialogProps {
  presetEntries: PresetEntry[];
  onApply: (entry: PresetEntry, fields: PresetApplyFields) => void;
}

function isSelectablePreset(entry: PresetEntry): boolean {
  const preset = entry.preset as unknown as {
    category?: string;
    isOfficial?: boolean;
    requiresOAuth?: boolean;
    providerType?: string;
  };
  if (preset.category === "official" || preset.isOfficial) return false;
  if (preset.requiresOAuth) return false;
  if (
    preset.providerType === "github_copilot" ||
    preset.providerType === "codex_oauth"
  ) {
    return false;
  }
  return true;
}

export function ApplyPresetToEditDialog({
  presetEntries,
  onApply,
}: ApplyPresetToEditDialogProps) {
  const { t } = useTranslation();
  const presetMeta = useEffectivePresetMeta();
  const { refresh: refreshPresets, isRefreshing } = useRefreshRemotePresets();
  const [open, setOpen] = useState(false);

  const selectableEntries = useMemo(
    () => presetEntries.filter(isSelectablePreset),
    [presetEntries],
  );

  if (selectableEntries.length === 0) {
    return null;
  }

  return (
    <>
      <div className="flex items-center justify-between gap-3 rounded-lg border border-border-default bg-bg-1 px-3.5 py-2.5">
        <div className="min-w-0 space-y-0.5">
          <div className="text-body font-medium text-fg-1">
            {t("providerForm.applyPresetEdit.bannerTitle", {
              defaultValue: "从预设更新配置",
            })}
          </div>
          <p className="text-caption text-fg-2">
            {t("providerForm.applyPresetEdit.bannerDesc", {
              defaultValue:
                "预设模型或地址更新后，可按预设选择性覆盖当前草稿，保留 API Key、备注与自定义请求头。",
            })}
          </p>
          <div className="flex flex-wrap items-center gap-1.5 text-caption text-fg-3">
            <span
              data-testid="preset-apply-version"
              data-version={presetMeta.effectiveVersion}
              title={t("presetSync.versionTitle", {
                version: presetMeta.effectiveVersion,
                source:
                  presetMeta.source === "remote"
                    ? t("presetSync.sourceRemote")
                    : t("presetSync.sourceBuiltin"),
              })}
            >
              {t("presetSync.versionShort", {
                version: presetMeta.effectiveVersion,
              })}
            </span>
            <Button
              type="button"
              variant="quiet"
              size="compact"
              className="h-6 gap-1 px-1.5 text-caption"
              onClick={() => void refreshPresets()}
              disabled={isRefreshing}
              aria-busy={isRefreshing}
              aria-label={t("presetSync.refresh")}
            >
              <RefreshCw
                className={cn("h-3 w-3", isRefreshing && "animate-spin")}
              />
              {t("presetSync.refresh")}
            </Button>
          </div>
        </div>
        <Button
          type="button"
          variant="outline"
          size="sm"
          className="shrink-0 gap-1.5"
          onClick={() => setOpen(true)}
        >
          <RefreshCw className="h-3.5 w-3.5" />
          {t("providerForm.applyPresetEdit.button", {
            defaultValue: "选择预设更新",
          })}
        </Button>
      </div>

      <V7Dialog open={open} width={560} onOpenChange={setOpen}>
        <ApplyPresetToEditDialogBody
          entries={selectableEntries}
          onApply={(entry, fields) => {
            onApply(entry, fields);
            setOpen(false);
          }}
          onCancel={() => setOpen(false)}
        />
      </V7Dialog>
    </>
  );
}

function ApplyPresetToEditDialogBody({
  entries,
  onApply,
  onCancel,
}: {
  entries: PresetEntry[];
  onApply: (entry: PresetEntry, fields: PresetApplyFields) => void;
  onCancel: () => void;
}) {
  const { t } = useTranslation();
  const presetMeta = useEffectivePresetMeta();
  const { refresh: refreshPresets, isRefreshing } = useRefreshRemotePresets();
  const searchAliases = useEffectiveSearchAliases();
  const [query, setQuery] = useState("");
  const [selectedId, setSelectedId] = useState<string>(
    () => entries[0]?.id ?? "",
  );
  const [fields, setFields] = useState<PresetApplyFields>({
    ...DEFAULT_PRESET_APPLY_FIELDS,
  });

  const filteredEntries = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return entries;
    return entries.filter((entry) => {
      const display = getPresetDisplayName(entry.preset, t).toLowerCase();
      const alias = (searchAliases[entry.preset.name] ?? "").toLowerCase();
      return (
        display.includes(q) ||
        entry.preset.name.toLowerCase().includes(q) ||
        alias.includes(q)
      );
    });
  }, [entries, query, searchAliases, t]);

  const selectedEntry =
    entries.find((item) => item.id === selectedId) ??
    filteredEntries[0] ??
    null;
  const hasAnyFieldChecked =
    fields.models || fields.endpoint || fields.identity || fields.name;

  const toggleField = (key: keyof PresetApplyFields) => {
    setFields((prev) => ({ ...prev, [key]: !prev[key] }));
  };

  return (
    <div className="space-y-4">
      <div className="flex items-start justify-between gap-3">
        <div className="min-w-0 space-y-1">
          <DialogTitle>
            {t("providerForm.applyPresetEdit.dialogTitle", {
              defaultValue: "从预设更新配置",
            })}
          </DialogTitle>
          <DialogDescription>
            {t("providerForm.applyPresetEdit.dialogDesc", {
              defaultValue:
                "选择目标预设并勾选要覆盖的字段。API Key、备注、用量脚本与自定义请求头将始终保留。",
            })}
          </DialogDescription>
        </div>
        <div className="flex shrink-0 items-center gap-1.5 text-caption text-fg-3">
          <span
            data-testid="preset-apply-dialog-version"
            data-version={presetMeta.effectiveVersion}
          >
            {t("presetSync.versionShort", {
              version: presetMeta.effectiveVersion,
            })}
          </span>
          <Button
            type="button"
            variant="quiet"
            size="compact"
            className="h-6 px-1.5"
            onClick={() => void refreshPresets()}
            disabled={isRefreshing}
            aria-busy={isRefreshing}
            aria-label={t("presetSync.refresh")}
          >
            <RefreshCw
              className={cn("h-3 w-3", isRefreshing && "animate-spin")}
            />
          </Button>
        </div>
      </div>

      <div className="space-y-2">
        <SearchField
          value={query}
          onValueChange={setQuery}
          clearLabel={t("common.clear", { defaultValue: "清空" })}
          placeholder={t("providerForm.applyPresetEdit.searchPlaceholder", {
            defaultValue: "搜索预设名称...",
          })}
        />
        <div className="max-h-48 divide-y divide-border-default overflow-y-auto rounded-md border border-border-default">
          {filteredEntries.length === 0 ? (
            <div className="p-4 text-center text-caption text-fg-3">
              {t("providerForm.applyPresetEdit.noMatch", {
                defaultValue: "未找到匹配的预设",
              })}
            </div>
          ) : (
            filteredEntries.map((entry) => {
              const label = getPresetDisplayName(entry.preset, t);
              const active = selectedEntry?.id === entry.id;
              return (
                <button
                  key={entry.id}
                  type="button"
                  onClick={() => setSelectedId(entry.id)}
                  className={cn(
                    "flex w-full items-center justify-between px-3 py-2 text-left text-body transition-colors",
                    active
                      ? "bg-primary/10 font-medium text-primary"
                      : "text-fg-1 hover:bg-bg-2",
                  )}
                >
                  <span className="truncate">{label}</span>
                  {entry.preset.websiteUrl && (
                    <span className="ml-2 max-w-[200px] truncate text-caption text-fg-3">
                      {entry.preset.websiteUrl}
                    </span>
                  )}
                </button>
              );
            })
          )}
        </div>
      </div>

      <div className="space-y-2 rounded-md border border-border-default bg-bg-1 p-3">
        <div className="text-caption font-medium text-fg-2">
          {t("providerForm.applyPresetEdit.fieldsLabel", {
            defaultValue: "勾选要覆盖的字段",
          })}
        </div>
        <div className="grid grid-cols-2 gap-2 text-body">
          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              className={CHECKBOX_CLASS}
              checked={fields.models}
              onChange={() => toggleField("models")}
            />
            <span>
              {t("providerForm.applyPresetEdit.fieldModels", {
                defaultValue: "模型列表与默认模型",
              })}
            </span>
          </label>
          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              className={CHECKBOX_CLASS}
              checked={fields.endpoint}
              onChange={() => toggleField("endpoint")}
            />
            <span>
              {t("providerForm.applyPresetEdit.fieldEndpoint", {
                defaultValue: "API 端点与上游协议",
              })}
            </span>
          </label>
          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              className={CHECKBOX_CLASS}
              checked={fields.identity}
              onChange={() => toggleField("identity")}
            />
            <span>
              {t("providerForm.applyPresetEdit.fieldIdentity", {
                defaultValue: "官网链接与图标",
              })}
            </span>
          </label>
          <label className="flex cursor-pointer items-center gap-2">
            <input
              type="checkbox"
              className={CHECKBOX_CLASS}
              checked={fields.name}
              onChange={() => toggleField("name")}
            />
            <span>
              {t("providerForm.applyPresetEdit.fieldName", {
                defaultValue: "卡片名称",
              })}
            </span>
          </label>
        </div>
        <p className="text-caption text-fg-3">
          {t("providerForm.applyPresetEdit.draftNotice", {
            defaultValue: "仅更新当前表单草稿，点击「保存」后才会写入配置。",
          })}
        </p>
      </div>

      <div className="flex justify-end gap-2">
        <Button type="button" variant="outline" onClick={onCancel}>
          {t("common.cancel", { defaultValue: "取消" })}
        </Button>
        <Button
          type="button"
          disabled={!selectedEntry || !hasAnyFieldChecked}
          onClick={() => {
            if (selectedEntry) {
              onApply(selectedEntry, fields);
            }
          }}
        >
          {t("providerForm.applyPresetEdit.apply", {
            defaultValue: "应用到草稿",
          })}
        </Button>
      </div>
    </div>
  );
}
