//! MCP (Model Context Protocol) 服务器管理模块
//!
//! 本模块负责 MCP 服务器配置的验证、同步和导入导出。
//!
//! ## 模块结构
//!
//! - `validation` - 服务器配置验证
//! - `claude` - Claude MCP 同步和导入
//! - `codex` - Codex MCP 同步和导入（含 TOML 转换）

pub mod agy;
mod claude;
mod codex;
pub(crate) mod validation;

// 重新导出公共 API
pub use claude::{import_from_claude, remove_server_from_claude, sync_single_server_to_claude};
pub use codex::{import_from_codex, remove_server_from_codex, sync_single_server_to_codex};

pub(crate) mod copilot;

pub(crate) type ImportSelection<'a> = Option<&'a std::collections::HashSet<String>>;

pub(crate) fn outside_selection(selection: ImportSelection<'_>, id: &str) -> bool {
    selection.is_some_and(|ids| !ids.contains(id))
}
