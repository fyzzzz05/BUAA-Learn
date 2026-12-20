## 变更说明 / Summary

<!-- 功能与修复合入 dev，阶段整合和发版由 dev 合入 main。简述本次变更。 -->

-

## 关联 Issue / Related Issues

<!-- 例如：Closes #12 -->

## 验证清单 / Verification

- [ ] 后端：`ruff check buaa_agent tests` 与 `python -m pytest -q` 通过
- [ ] 前端：`npm --prefix frontend run typecheck`、`npm --prefix frontend run build -- --desktop-only` 与 `npm --prefix frontend test` 通过
- [ ] 涉及原生代码时，分别在 `native/core` 和 `src-tauri` 运行 `cargo test --locked`
- [ ] 桌面端：`npm --prefix desktop test` 通过
- [ ] 界面改动已遵循 [AGENTS.md](AGENTS.md) 中的组件与文案约定（如单选下拉使用 Base UI Combobox、侧栏使用 `SidebarProvider` 等）

## 截图或录屏（如涉及 UI 变更）/ Screenshots

<!-- 贴上前后对比截图 -->
