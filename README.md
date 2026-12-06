# CC Switch Mine

面向 **Claude Code、Claude Desktop、Codex、Antigravity、GitHub Copilot CLI** 的桌面供应商管理工具。

CC Switch Mine 是 [CC Switch](https://github.com/farion1231/cc-switch) 的个人定制分支：保留供应商切换、本地路由与聚合等核心能力，收敛为上述 5 款应用，并使用独立品牌、数据目录和更新源。

[下载最新版](https://github.com/dooooraemon/cc-switch-mine/releases/latest) · [问题反馈](https://github.com/dooooraemon/cc-switch-mine/issues) · [更新记录](CHANGELOG.md) · [MIT License](LICENSE)

## 本分支范围

- 应用：Claude Code、Claude Desktop、Codex、Antigravity、GitHub Copilot CLI。
- 界面与文档：以简体中文为准，不再维护上游的多语言界面。
- 更新：只检查本项目 GitHub Releases，不连接上游发布通道。
- 数据：默认使用独立的 `~/.cc-switch-mine/` 配置目录。
- 分发：目前只提供 **Windows x64 MSI**。

> 上游 README 中涉及的其他应用、云同步、多语言界面等功能不一定存在于本分支，请以当前源码和本项目 Releases 为准。

## 功能概览

### 供应商管理

- 用供应商卡片保存接口地址、密钥和完整配置，一键切换。
- 支持官方账号、第三方中转、自定义 API 兼容端点及常见供应商预设。
- 支持导入现有配置、深链接导入，以及 MCP 批量导入。
- 供应商可分别配置模型、接口协议、请求参数和用量查询。

### 直连、路由与聚合

- **直连**：把供应商配置直接写入目标应用。
- **路由**：由本地路由统一转发，可做协议转换、模型映射和请求改写。
- **聚合**：把多家供应商的模型放进同一模型列表，并按需配置子代理模型。

Claude Code、Codex、Antigravity 支持完整的本地路由、故障转移和聚合；Claude Desktop 支持路由和聚合；GitHub Copilot CLI 使用官方登录或 BYOK 卡片，不提供代理接管。

### 统一管理

- **MCP**：集中管理服务器配置并同步到支持的应用。
- **Skills**：安装、导入、编辑和同步技能。
- **提示词**：维护各应用共用的提示词配置。
- **会话**：浏览并继续本机会话记录。
- **用量统计**：查看请求量、模型用量和供应商额度。
- **授权中心**：管理 Claude、Codex、Antigravity、GitHub Copilot 等托管账号。

## 下载与安装

1. 打开 [Releases](https://github.com/dooooraemon/cc-switch-mine/releases/latest)。
2. 下载 `CC-Switch-Mine-v<版本号>-Windows.msi`。
3. 按安装向导完成安装；当前为每用户安装，通常无需管理员权限。
4. 首次启动前确保系统已安装 Microsoft Edge WebView2 Runtime。Windows 10/11 通常已预装。

安装包默认未做商业代码签名。若 Windows SmartScreen 提示“未知发布者”，请先核对文件来源与发布页中的 SHA-256，再选择继续。

## 快速使用

1. 在左侧选择要管理的应用。
2. 导入当前配置，或新建一张供应商卡片。
3. 必要时测试接口，然后切换到目标供应商。
4. 根据需要在页面顶部选择“直连”“路由”或“聚合”。
5. 切换后如应用未立即生效，重新启动对应客户端。

Claude Desktop、Antigravity Desktop 等客户端通常需要重启后才能读取新配置。

## 数据与安全

- 默认数据目录：`~/.cc-switch-mine/`。
- 设置中可指定自定义配置目录。
- 供应商配置、会话索引和本地数据库保存在本机。
- 切换到路由模式时，请求会由本机路由转发到你配置的供应商，不会转发到本项目自建服务器。
- 升级、迁移或手工整理配置前，建议先备份整个数据目录。
- 本分支与上游 CC Switch 使用不同默认目录和更新源，不要把两者的运行数据混用。

## 本地开发

环境要求：

- Node.js 22
- pnpm 10
- Rust 1.95
- Tauri 2 所需的 Windows 构建依赖

```powershell
pnpm install
pnpm dev
```

常用校验：

```powershell
pnpm typecheck
pnpm test:unit
pnpm format:check
```

构建 Windows x64 MSI 前先同步递增 `package.json`、`src-tauri/tauri.conf.json` 和 `src-tauri/Cargo.toml` 中的版本号，然后执行：

```powershell
pnpm tauri build --bundles msi
```

如果 PowerShell 执行策略限制 `pnpm`，可改用：

```powershell
pnpm.cmd tauri build --bundles msi
```

## 与上游的关系

本项目基于 [farion1231/cc-switch](https://github.com/farion1231/cc-switch) 修改，遵循 MIT License。上游版权归原作者及贡献者所有；本分支的定制功能、发行包和支持范围由本项目单独维护。

## License

[MIT](LICENSE)