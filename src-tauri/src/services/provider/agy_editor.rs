//! Antigravity 供应商编辑器：底部显示「切到这张卡之后 `~/.gemini/config/config.json` 的样子」。
//!
//! - 显示：在内存里对当前 live 做一次切换投影（和切换用同一个补丁）：`gateway`、`models`、
//!   `caCertPath` 换成这张卡的，其余（`plugins`、`sidecars`、`userSettings`…）是 live 原样。
//!   投影放在行的 [`LIVE_CONFIG_KEY`] 下交给前端；行本身的形状不变（旧版同步过来照样能用）。
//! - 保存：关键字段由表单上的选项决定（地址、Key、协议、模型、CA 证书都在行里），编辑器里
//!   这几个键改了也不存，前端每次改选项都会重新投影覆盖它们。其余改动是 agy 的全局设置，经
//!   引擎写进 live，只改用户动过的键。编辑的是当前卡时，关键字段在同一次写入里也换进 live。
//! - 三方比较：每个改动都带着打开编辑器时的原值，live 里已经被别的程序改成了第三个值就算
//!   冲突，由用户选保留哪一边。改动的粒度同 Gemini CLI 的 settings.json：按叶子。

use std::path::Path;

use serde_json::{Map, Value};

use crate::error::AppError;
use crate::live::engine::read_current;
use crate::live::floor;
use crate::live::patch::json::{self as patch_json, value_at, JsonPatch};
use crate::live::patch::{KeyPath, LivePatch, LiveWriteError};
use crate::live::project::agy::direct_patch;
use crate::store::AppState;

use super::agy_direct;
use super::claude_editor::{ConflictPolicy, EditorView, JsonChange};

/// 编辑器显示的 `config.json` 放在行的这个键下；存行前去掉。
pub const LIVE_CONFIG_KEY: &str = "liveConfig";

/// CC Switch 在 `config.json` 里拥有的顶层键：关键字段和独有字段。
fn owned_top(key: &str) -> bool {
    floor::agy_floor_top(key) || floor::AGY_EXCLUSIVE_TOP.contains(&key)
}

/// 行里去掉编辑器显示用的 [`LIVE_CONFIG_KEY`]。
pub fn strip_live_config(row: &Value) -> Value {
    let mut row = row.clone();
    if let Some(map) = row.as_object_mut() {
        map.shift_remove(LIVE_CONFIG_KEY);
    }
    row
}

/// 编辑器显示的内容。`settings_config` 是这张卡的行；`category` 用来认出官方卡。
///
/// 全量独有模式：不再读取 live `config.json`，直接基于卡片自身的 `liveConfig`（没有时为空对象）
/// 投影当前表单的 `gateway`、`models`、`caCertPath`。
pub fn view(
    _state: &AppState,
    settings_config: &Value,
    category: Option<&str>,
) -> Result<EditorView, AppError> {
    let row = settings_config.clone();
    let official = crate::provider::is_official_category(category);
    let Ok(target) = agy_direct::projection_of(&row, official) else {
        return Ok(EditorView {
            settings: row,
            inactive: Vec::new(),
        });
    };

    let mut doc = row
        .get(LIVE_CONFIG_KEY)
        .filter(|value| value.is_object())
        .cloned()
        .unwrap_or_else(|| Value::Object(Map::new()));
    direct_patch(None, &target).apply_to(std::path::Path::new("config.json"), &mut doc)?;

    let mut shown = row.as_object().cloned().unwrap_or_default();
    shown.insert(LIVE_CONFIG_KEY.to_string(), doc);
    Ok(EditorView {
        settings: Value::Object(shown),
        inactive: Vec::new(),
    })
}

/// 一次编辑器保存要写进 `config.json` 的全局改动。
#[derive(Debug, Clone, Default)]
pub(crate) struct AgyEdits {
    changes: Vec<JsonChange>,
    on_conflict: ConflictPolicy,
}

impl AgyEdits {
    pub(crate) fn is_empty(&self) -> bool {
        self.changes.is_empty()
    }

    #[cfg(test)]
    fn paths(&self) -> Vec<String> {
        self.changes
            .iter()
            .map(|change| change.path.to_string())
            .collect()
    }
}

/// 一次编辑器保存：存进行的内容，和要写进 live 的全局改动。
pub(crate) struct AgyEditorPlan {
    pub row_settings: Value,
    pub edits: AgyEdits,
}

/// 显示的 `config.json` 去掉 CC Switch 拥有的顶层键。不是对象（没有、或用户改成了别的）
/// 时为 `None`。
fn global_part(row: &Value) -> Option<Map<String, Value>> {
    let mut doc = row.get(LIVE_CONFIG_KEY)?.as_object()?.clone();
    doc.retain(|key, _| !owned_top(key));
    Some(doc)
}

/// 全量独有模式：保留卡片中的 `liveConfig`，不再 diff 剥离共享字段写回 live。
pub(crate) fn plan_save(
    edited: &Value,
    _base: &Value,
    on_conflict: ConflictPolicy,
) -> Result<AgyEditorPlan, AppError> {
    if let Some(shown) = edited.get(LIVE_CONFIG_KEY) {
        if !shown.is_object() {
            return Err(AppError::localized(
                "provider.agy.editor.invalid_shape",
                format!("config.json 必须是 JSON 对象，现在是：{shown}"),
                format!("config.json must be a JSON object, got: {shown}"),
            ));
        }
    }
    Ok(AgyEditorPlan {
        row_settings: edited.clone(),
        edits: AgyEdits {
            changes: Vec::new(),
            on_conflict,
        },
    })
}

/// 两边都是对象就往下比；否则整个值算一处改动。先按原有顺序，新加的键排在后面。
fn diff_objects(
    parent: &KeyPath,
    before: &Map<String, Value>,
    after: &Map<String, Value>,
    changes: &mut Vec<JsonChange>,
) {
    let keys = before
        .keys()
        .chain(after.keys().filter(|key| !before.contains_key(*key)));
    for key in keys {
        match (before.get(key), after.get(key)) {
            (Some(Value::Object(old)), Some(Value::Object(new))) => {
                diff_objects(&parent.child(key), old, new, changes)
            }
            (old, new) if old != new => changes.push(JsonChange {
                path: parent.child(key),
                before: old.cloned(),
                after: new.cloned(),
            }),
            _ => {}
        }
    }
}

/// 写 `config.json`：先按三方比较应用编辑器的全局改动，再换关键字段。全局改动不含
/// CC Switch 拥有的顶层键，两步互不覆盖。
pub(crate) struct ConfigWrite<'a> {
    pub edits: Option<&'a AgyEdits>,
    pub key_fields: Option<&'a JsonPatch>,
}

impl LivePatch for ConfigWrite<'_> {
    fn apply(&self, path: &Path, pre: Option<&[u8]>) -> Result<Vec<u8>, LiveWriteError> {
        let (mut doc, style) = patch_json::parse(path, pre)?;
        if let Some(edits) = self.edits.filter(|edits| !edits.is_empty()) {
            let accepted = edits.on_conflict.resolve(path, &edits.changes, |change| {
                change.conflicts_with(value_at(&doc, &change.path))
            })?;
            JsonChange::patch(&accepted).apply_to(path, &mut doc)?;
        }
        if let Some(key_fields) = self.key_fields {
            key_fields.apply_to(path, &mut doc)?;
        }
        patch_json::serialize(path, &doc, &style)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn shown(config: Value) -> Value {
        json!({
            "env": { "GEMINI_API_KEY": "k", "GOOGLE_GEMINI_BASE_URL": "https://relay.example" },
            "gateway": { "models": ["m1"] },
            LIVE_CONFIG_KEY: config,
        })
    }

    const BASE: &str = r#"{
        "plugins": { "a": { "enabled": true } },
        "userSettings": { "theme": "dark", "font": 12 },
        "gateway": { "enabled": true, "url": "https://relay.example", "apiKey": "k" },
        "models": { "defaultModelId": "m1", "list": [{ "modelId": "m1" }] }
    }"#;

    #[test]
    fn plan_save_keeps_live_config_and_produces_no_global_edits() {
        let base: Value = serde_json::from_str(BASE).unwrap();
        let mut edited = base.clone();
        edited["userSettings"]["theme"] = json!("light");
        edited["sidecars"] = json!({ "x": 1 });
        let row = shown(edited.clone());
        let plan = plan_save(&row, &shown(base), ConflictPolicy::Refuse).unwrap();
        assert!(plan.edits.is_empty());
        assert_eq!(plan.row_settings, row);
    }

    #[test]
    fn rows_without_a_shown_config_save_as_they_are() {
        let row = json!({ "env": { "GEMINI_API_KEY": "k" } });
        let plan = plan_save(&row, &json!({}), ConflictPolicy::Refuse).unwrap();
        assert_eq!(plan.row_settings, row);
        assert!(plan.edits.is_empty());
    }

    #[test]
    fn a_non_object_config_is_rejected() {
        assert!(plan_save(
            &shown(json!([1])),
            &shown(json!({})),
            ConflictPolicy::Refuse
        )
        .is_err());
    }

    #[test]
    fn view_projects_only_card_own_live_config_without_reading_disk() {
        let state = AppState::new(std::sync::Arc::new(
            crate::database::Database::memory().unwrap(),
        ));
        let row = json!({
            "env": {
                "GEMINI_API_KEY": "sk-card",
                "GOOGLE_GEMINI_BASE_URL": "https://card.example"
            },
            "gateway": { "models": ["m1"] },
            "liveConfig": {
                "userSettings": { "theme": "light" },
                "sidecars": { "x": 1 }
            }
        });
        let viewed = view(&state, &row, Some("custom")).unwrap();
        assert!(viewed.inactive.is_empty());
        let live_cfg = &viewed.settings[LIVE_CONFIG_KEY];
        assert_eq!(live_cfg["userSettings"]["theme"], "light");
        assert_eq!(live_cfg["sidecars"]["x"], 1);
        assert_eq!(live_cfg["gateway"]["url"], "https://card.example");
        assert_eq!(live_cfg["gateway"]["apiKey"], "sk-card");
    }
}
