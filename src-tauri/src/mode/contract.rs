//! 客户端契约：代理模式下写进客户端文件的内容。
//!
//! 契约由路由供应商和本地代理地址决定。代理内切换时，新路由的契约和当前的摘要相同，
//! 客户端文件就不读也不写，只换代理的上游；不同（独有字段、模型别名的 1M 标记、显示名
//! 不同，或代理地址变了）时，在同一个操作里先改写客户端，再发布路由。

use crate::live::engine::sha256_hex;
use serde_json::{json, Map, Value};

use crate::live::project::agy::AgyProjection;
use crate::live::project::claude::ClaudeProjection;

use super::state::Contract;

pub const CONTRACT_VERSION: u32 = 1;

fn key_of(parts: &Value) -> String {
    sha256_hex(&serde_json::to_vec(parts).expect("contract parts serialize"))
}

/// Claude Code：契约就是代理投影里的关键字段和独有字段。顶层关键字段只有聚合模式才有
/// （`modelPicker`），没有时不进摘要，路由模式的契约和原来逐字节一致。
pub fn claude(projection: &ClaudeProjection) -> Contract {
    let mut parts = json!({
        "app": "claude",
        "version": CONTRACT_VERSION,
        "env": sorted(&projection.env),
        "exclusive": sorted(&projection.exclusive),
    });
    if !projection.top.is_empty() {
        parts["top"] = sorted(&projection.top);
    }
    Contract {
        version: CONTRACT_VERSION,
        key: key_of(&parts),
        exclusive: projection.exclusive.clone(),
    }
}

/// Claude Code 全量覆写模式（聚合模式与路由模式都走）的契约：在 [`claude`] 的投影摘要之外
/// 再计入最终写入的完整字节。卡片上的非 floor 字段（`skipWebFetchPreflight`、`attribution`、
/// 自定义 `env`、`modelPicker`、`modelSettings` 等）不进投影，但它们的变化或切换到另一张仅
/// 这些字段不同的卡片同样要触发重写；字节完全相同时仍然跳过冗余写入。
pub fn claude_whole(projection: &ClaudeProjection, bytes: &[u8]) -> Contract {
    let mut contract = claude(projection);
    contract.key = key_of(&json!({
        "app": "claude-whole",
        "version": CONTRACT_VERSION,
        "key": contract.key,
        "bytes": sha256_hex(bytes),
    }));
    contract
}

/// Antigravity：网关块（代理地址、占位 Key、协议）和 openai 协议下的模型表。genai 的模型表由
/// 代理现场返回，不在契约里，所以同协议换路由契约不变、不碰文件。
pub fn agy(projection: &AgyProjection) -> Contract {
    Contract {
        version: CONTRACT_VERSION,
        key: key_of(&json!({
            "app": "agy",
            "version": CONTRACT_VERSION,
            "top": sorted(&projection.top),
        })),
        exclusive: Map::new(),
    }
}

/// Claude Desktop：路由模式写进 profile 的网关设置（本地路由地址、gateway token、路由那家的
/// 模型列表）。模型列表跟着路由那家变，换路由时多半要重写文件、重启 Desktop。
pub fn claude_desktop(profile: &Value) -> Contract {
    Contract {
        version: CONTRACT_VERSION,
        key: key_of(&json!({
            "app": "claude-desktop",
            "version": CONTRACT_VERSION,
            "profile": profile,
        })),
        exclusive: Map::new(),
    }
}

fn sorted(map: &Map<String, Value>) -> Value {
    let mut entries: Vec<_> = map.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    Value::Array(
        entries
            .into_iter()
            .map(|(key, value)| json!([key, value]))
            .collect(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::project::claude::{proxy_projection, ProxyAuth};

    fn contract_for(row: Value, url: &str) -> Contract {
        claude(&proxy_projection(
            &ClaudeProjection::of(&row),
            "Route",
            url,
            ProxyAuth::AuthToken,
            None,
        ))
    }

    #[test]
    fn providers_with_the_same_client_view_share_a_contract() {
        let a = json!({ "env": {
            "ANTHROPIC_BASE_URL": "https://a.example",
            "ANTHROPIC_AUTH_TOKEN": "sk-a",
            "ANTHROPIC_MODEL": "claude-sonnet-4-6"
        }});
        let b = json!({ "env": {
            "ANTHROPIC_BASE_URL": "https://b.example",
            "ANTHROPIC_AUTH_TOKEN": "sk-b",
            "ANTHROPIC_MODEL": "claude-sonnet-4-6"
        }});
        assert_eq!(
            contract_for(a, "http://127.0.0.1:15721").key,
            contract_for(b, "http://127.0.0.1:15721").key
        );
    }

    #[test]
    fn exclusive_fields_and_the_proxy_address_change_the_contract() {
        let plain = json!({ "env": { "ANTHROPIC_AUTH_TOKEN": "sk" }});
        let artifact_off = json!({ "env": {
            "ANTHROPIC_AUTH_TOKEN": "sk",
            "CLAUDE_CODE_DISABLE_ARTIFACT": "1"
        }});
        let base = contract_for(plain.clone(), "http://127.0.0.1:15721");
        assert_ne!(
            base.key,
            contract_for(artifact_off, "http://127.0.0.1:15721").key
        );
        assert_ne!(base.key, contract_for(plain, "http://127.0.0.1:15722").key);
    }

    #[test]
    fn the_contract_ignores_map_order() {
        let first = json!({ "env": {
            "ANTHROPIC_AUTH_TOKEN": "sk",
            "CLAUDE_CODE_DISABLE_ARTIFACT": "1",
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "8192"
        }});
        let second = json!({ "env": {
            "CLAUDE_CODE_MAX_OUTPUT_TOKENS": "8192",
            "CLAUDE_CODE_DISABLE_ARTIFACT": "1",
            "ANTHROPIC_AUTH_TOKEN": "sk"
        }});
        assert_eq!(
            contract_for(first, "http://127.0.0.1:15721").key,
            contract_for(second, "http://127.0.0.1:15721").key
        );
    }

    #[test]
    fn whole_bytes_change_the_claude_whole_contract_even_below_the_floor() {
        let projection = proxy_projection(
            &ClaudeProjection::of(&json!({ "env": {
                "ANTHROPIC_BASE_URL": "https://a.example",
                "ANTHROPIC_AUTH_TOKEN": "sk-a"
            }})),
            "Route",
            "http://127.0.0.1:15721",
            ProxyAuth::AuthToken,
            None,
        );
        let first = br#"{"skipWebFetchPreflight":true}"#;
        let second = br#"{"skipWebFetchPreflight":false}"#;

        // 投影不变：`claude` 的摘要相同，`claude_whole` 能看出字节差异。
        let plain = claude(&projection);
        assert_eq!(plain.key, claude(&projection).key);
        assert_eq!(
            claude_whole(&projection, first).key,
            claude_whole(&projection, first).key
        );
        assert_ne!(
            claude_whole(&projection, first).key,
            claude_whole(&projection, second).key
        );
        assert_eq!(claude_whole(&projection, first).exclusive, plain.exclusive);
    }
}
