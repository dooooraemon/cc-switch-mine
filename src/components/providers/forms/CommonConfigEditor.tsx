import { useTranslation } from "react-i18next";
import { useEffect, useState, useCallback, useMemo } from "react";
import { Label } from "@/components/ui/label";
import { HelpTip } from "@/components/ui/help-tip";
import JsonEditor from "@/components/JsonEditor";
import { CLAUDE_AUTO_MODE_SERVER_ENV } from "@/utils/claudeEditorOverlay";
import { MergeLiveSharedButton } from "./MergeLiveSharedButton";

/** 编辑框上方的快捷开关，顺序即显示顺序；文案在 `claudeConfig.<key>` 和 `claudeConfig.<key>Help`。 */
const QUICK_TOGGLES = [
  "hideAttribution",
  "enableToolSearch",
  "disableAutoUpgrade",
  "disableArtifact",
  "disableAutoModeServer",
  "skipWebFetchPreflight",
] as const;

interface CommonConfigEditorProps {
  value: string;
  onChange: (value: string) => void;
}

export function CommonConfigEditor({
  value,
  onChange,
}: CommonConfigEditorProps) {
  const { t } = useTranslation();
  const [isDarkMode, setIsDarkMode] = useState(false);

  useEffect(() => {
    setIsDarkMode(document.documentElement.classList.contains("dark"));

    const observer = new MutationObserver(() => {
      setIsDarkMode(document.documentElement.classList.contains("dark"));
    });

    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ["class"],
    });

    return () => observer.disconnect();
  }, []);

  // Mirror value prop to local state so checkbox toggles and JsonEditor stay in sync
  // (parent uses form.getValues which doesn't trigger re-renders)
  const [localValue, setLocalValue] = useState(value);

  useEffect(() => {
    setLocalValue(value);
  }, [value]);

  const handleLocalChange = useCallback(
    (newValue: string) => {
      setLocalValue(newValue);
      onChange(newValue);
    },
    [onChange],
  );

  const toggleStates = useMemo(() => {
    try {
      const config = JSON.parse(localValue);
      return {
        hideAttribution:
          config?.attribution?.commit === "" &&
          config?.attribution?.pr === "" &&
          config?.attribution?.sessionUrl === false,
        enableToolSearch:
          config?.env?.ENABLE_TOOL_SEARCH === "true" ||
          config?.env?.ENABLE_TOOL_SEARCH === "1",
        disableAutoUpgrade:
          config?.env?.DISABLE_AUTOUPDATER === "1" ||
          config?.env?.DISABLE_AUTOUPDATER === 1,
        disableArtifact:
          config?.env?.CLAUDE_CODE_DISABLE_ARTIFACT === "1" ||
          config?.env?.CLAUDE_CODE_DISABLE_ARTIFACT === 1,
        disableAutoModeServer:
          config?.env?.[CLAUDE_AUTO_MODE_SERVER_ENV] === "0" ||
          config?.env?.[CLAUDE_AUTO_MODE_SERVER_ENV] === 0,
        skipWebFetchPreflight: config?.skipWebFetchPreflight === true,
      };
    } catch {
      return {
        hideAttribution: false,
        enableToolSearch: false,
        disableAutoUpgrade: false,
        disableArtifact: false,
        disableAutoModeServer: false,
        skipWebFetchPreflight: false,
      };
    }
  }, [localValue]);

  const handleToggle = useCallback(
    (toggleKey: (typeof QUICK_TOGGLES)[number], checked: boolean) => {
      try {
        const config = JSON.parse(localValue || "{}");

        switch (toggleKey) {
          case "hideAttribution":
            if (checked) {
              config.attribution = { commit: "", pr: "", sessionUrl: false };
            } else {
              delete config.attribution;
            }
            break;
          case "enableToolSearch":
            if (!config.env) config.env = {};
            if (checked) {
              config.env.ENABLE_TOOL_SEARCH = "true";
            } else {
              delete config.env.ENABLE_TOOL_SEARCH;
              if (Object.keys(config.env).length === 0) delete config.env;
            }
            break;
          case "disableAutoUpgrade":
            if (!config.env) config.env = {};
            if (checked) {
              config.env.DISABLE_AUTOUPDATER = "1";
            } else {
              delete config.env.DISABLE_AUTOUPDATER;
              if (Object.keys(config.env).length === 0) delete config.env;
            }
            break;
          case "disableArtifact":
            // 第三方网关（如 DeepSeek）用严格 JSON Schema 校验工具定义，
            // Artifact 工具灰度中的 \p{..} 正则会让每个请求 400；
            // 该变量让 Claude Code 压根不把 Artifact 放进 tools 数组。
            if (!config.env) config.env = {};
            if (checked) {
              config.env.CLAUDE_CODE_DISABLE_ARTIFACT = "1";
            } else {
              delete config.env.CLAUDE_CODE_DISABLE_ARTIFACT;
              if (Object.keys(config.env).length === 0) delete config.env;
            }
            break;
          case "disableAutoModeServer":
            if (!config.env) config.env = {};
            if (checked) {
              config.env[CLAUDE_AUTO_MODE_SERVER_ENV] = "0";
            } else {
              delete config.env[CLAUDE_AUTO_MODE_SERVER_ENV];
              if (Object.keys(config.env).length === 0) delete config.env;
            }
            break;
          case "skipWebFetchPreflight":
            if (checked) {
              config.skipWebFetchPreflight = true;
            } else {
              delete config.skipWebFetchPreflight;
            }
            break;
        }

        handleLocalChange(JSON.stringify(config, null, 2));
      } catch {
        // Don't modify if JSON is invalid
      }
    },
    [localValue, handleLocalChange],
  );

  return (
    <div className="space-y-2">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Label htmlFor="settingsConfig">{t("provider.configJson")}</Label>
        <MergeLiveSharedButton
          appId="claude"
          currentValue={localValue}
          onMerged={handleLocalChange}
        />
      </div>
      <p className="text-xs text-fg-2">
        {t("claudeConfig.keyFieldsHint", {
          defaultValue:
            "每张卡片保存并拥有自己的完整配置；切换或应用当前卡片时将全量覆盖写入 ~/.claude/settings.json。",
        })}
      </p>
      <div className="flex flex-wrap items-center gap-x-4 gap-y-1">
        {QUICK_TOGGLES.map((key) => (
          <span key={key} className="inline-flex items-center gap-1">
            <label className="inline-flex items-center gap-2 text-sm text-fg-2 cursor-pointer">
              <input
                type="checkbox"
                checked={toggleStates[key]}
                onChange={(e) => handleToggle(key, e.target.checked)}
                className="ui-checkbox"
              />
              <span>{t(`claudeConfig.${key}`)}</span>
            </label>
            <HelpTip title={t(`claudeConfig.${key}`)}>
              {t(`claudeConfig.${key}Help`)}
            </HelpTip>
          </span>
        ))}
      </div>
      <JsonEditor
        value={localValue}
        onChange={handleLocalChange}
        ariaLabel={t("provider.configJson")}
        placeholder={`{
  "env": {
    "ANTHROPIC_BASE_URL": "https://your-api-endpoint.com",
    "ANTHROPIC_AUTH_TOKEN": "your-api-key-here"
  }
}`}
        darkMode={isDarkMode}
        rows={3}
        showValidation={true}
        language="json"
      />
    </div>
  );
}
