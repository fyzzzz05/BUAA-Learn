# buaa-core

`src-tauri` 通过 Cargo 路径依赖使用这个 Rust 库。它提供学校数据解析、课堂材料处理、课件去重与 PDF 生成、笔记分析、作业与事项证据校验、搜索和 SQLite 持久化。

`store.rs` 负责数据库连接与基础记录操作。`store/` 下的模块按业务组织查询、写入和旧数据导入。网络会话、后台任务、导出目录和 HTTP 接口由应用层管理，详见[架构说明](../../docs/architecture.md)。

在仓库根目录运行以下命令。

```sh
cargo test --locked --manifest-path native/core/Cargo.toml
cargo clippy --locked --manifest-path native/core/Cargo.toml --all-targets -- -D warnings
```
