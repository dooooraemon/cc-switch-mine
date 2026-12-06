---
id: "DOC-KNOWLEDGE-README"
title: "工程知识库使用指南"
document_type: "guide"
status: "draft"
targets:
  - "ALL"
keywords:
  - "知识库"
  - "文档规范"
  - "使用指南"
  - "维护流程"
source_files:
  - "docs/knowledge/CATALOG.md"
entry_symbols: []
related_documents:
  - "./CATALOG.md"
last_verified: "2026-12-06"
source_revision: "unavailable"
verified_by: "待核验"
verification_scope: "初始化骨架，尚未关联业务源码"
invalidated_by:
  - "docs/knowledge/CATALOG.md"
---

# 工程知识库使用指南

本目录保存经过组织和核验的长期工程知识，帮助开发者与各类开发代理先定位稳定契约，再定向核对源码，减少盲目扫描。

## 1. 核心原则与事实优先级

知识库不是源码副本，也不能替代构建、测试和实测证据。发生冲突时按以下顺序裁决：

1. 可复现的构建结果、运行日志、测试、协议报文或硬件实测证据。
2. 当前仓库的源码、头文件、构建/工程配置。
3. 状态为 `verified` 且适用范围仍匹配的本知识库文档。
4. `draft`、`planned`、`stale` 文档或历史 `TaskList/` 归档。
5. 文件名、目录名、经验记忆和未核实推断。

## 2. 快速检索顺序

1. 遵守工程根目录的常驻规则文件（`AGENTS.md` / `CLAUDE.md` / `README.md`）。
2. 在 [CATALOG.md](./CATALOG.md) 中检索关键词、模块名或符号名。
3. 仅读取命中的功能、模块、接口、契约或架构决策文档。
4. 若存在 `PROJECT_MAP.md` 且工程结构/目标边界不清晰时，读取它。
5. 按文档中的 `source_files` 和 `entry_symbols` 回到源码核对直接证据。

## 3. 目录按需规划

子目录按需懒创建，不为尚无内容的分类建立空目录：

```text
docs/knowledge/
├── README.md          # 本使用指南
├── CATALOG.md         # 关键词 -> 文档/源码的统一路由表
├── PROJECT_MAP.md     # 工程结构、构建目标与风险地图（按需）
├── features/          # 跨模块端到端功能链路
├── modules/           # 单模块职责、边界与内部模型（modules/<module>/README.md）
├── interfaces/        # 单接口或紧密接口组的稳定契约
├── contracts/         # 参数、配置、错误码、协议与共享数据契约
├── workflows/         # 构建、调试、测试与发布流程
└── decisions/         # 架构决策记录（ADR，0001-<slug>.md 递增编号）
```

## 4. 文档状态定义

| 状态 | 含义 | 使用限制 |
|---|---|---|
| `verified` | 已核对源码、配置及适用证据 | 可作契约参考，修改代码前仍需核对直接声明和调用点 |
| `draft` | 已有内容但核验未完成 | 仅作检索线索，关键结论必须回源码确认 |
| `planned` | 仅登记路由，文件尚未创建 | 不得作为设计或实现依据 |
| `stale` | 关联源码或配置已变化 | 重新核验更新前不得信赖 |
| `deprecated` | 已废弃，仅保留历史背景 | 不用于新设计 |

## 5. 维护约定

- 文件与目录统一使用小写 ASCII `kebab-case`，正文使用简体中文与 UTF-8。
- 源码引用使用仓库相对路径与稳定符号名，不使用易漂移的行号。
- 新增、更新或标记 `stale` 文档后，同步更新 [CATALOG.md](./CATALOG.md)。
