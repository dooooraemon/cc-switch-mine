import { useTranslation } from "react-i18next";
import JsonEditor from "@/components/JsonEditor";
import { HelpTip } from "@/components/ui/help-tip";
import { useDarkMode } from "@/hooks/useDarkMode";
import { MergeLiveSharedButton } from "./MergeLiveSharedButton";

interface AgyConfigEditorProps {
  value: string;
  onChange: (value: string) => void;
  error?: string;
}

/**
 * Antigravity 编辑器底部：切到这张卡之后 `~/.gemini/config/config.json` 的样子（后端投影，
 * 见 `agy_editor.rs`）。网关那几个键由上面的选项决定，其余是 agy 的全局设置。
 */
export function AgyConfigEditor({
  value,
  onChange,
  error,
}: AgyConfigEditorProps) {
  const { t } = useTranslation();
  const isDarkMode = useDarkMode();

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <div className="flex items-center gap-0.5">
          <label
            htmlFor="agyConfigJson"
            className="block text-sm font-medium text-fg-1"
          >
            {t("provider.form.agy.configJson")}
          </label>
          <HelpTip title={t("provider.form.agy.configJson")}>
            {t("provider.form.agy.configJsonHelp")}
          </HelpTip>
        </div>
        <MergeLiveSharedButton
          appId="agy"
          currentValue={value}
          onMerged={onChange}
        />
      </div>
      {/* 改了不保存、要重启这类后果留在页面上，不进「?」 */}
      <p className="text-xs text-fg-2">
        {t("provider.form.agy.keyFieldsHint")}
      </p>
      <JsonEditor
        value={value}
        onChange={onChange}
        darkMode={isDarkMode}
        rows={8}
        showValidation={true}
        language="json"
      />
      {error && <p className="text-xs text-danger-text">{error}</p>}
    </div>
  );
}
