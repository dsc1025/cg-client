---
name: cg-client-rust
description: 在 CG-CLIENT 仓库中编写、审查、调试或重构 Rust 客户端时使用，包括客户端功能、界面、网络、渲染、Cargo 依赖和编译错误。仅处理文档、资源或其他语言时跳过。
---

先读取用户目录下的共享规范 ~/.codex/skills/rust-router/SKILL.md。依据实际 Rust 任务选择相关模块，按 ~/.codex/skills/<模块名>/SKILL.md 读取本地原文。相对资源路径从该模块目录解析。

编写或审查代码时参考 coding-guidelines。按问题选择所有权 m01-ownership、资源 m02-resource、并发 m07-concurrency、性能 m10-performance 或 unsafe-checker 等模块。避免一次加载整套。以当前 Cargo.toml、工具链和仓库约束为准。

共享文件缺失时说明缺失项，不自动下载。遵守用户指定的操作范围，分析请求只读，不因共享规范扩大执行权限。
