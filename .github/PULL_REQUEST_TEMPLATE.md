## 变更说明 / Summary

<!-- 简述本次 PR 解决的问题或新增的能力 -->

-

## 关联 Issue / Related Issues

<!-- 例如：Closes #12 -->

## 验证清单 / Verification

- [ ] 后端：`ruff check buaa_agent tests` 与 `python -m pytest -q` 通过
- [ ] 前端：`npm --prefix frontend run typecheck`、`npm --prefix frontend run build -- --desktop-only` 与 `npm --prefix frontend run test:timetable` 通过
- [ ] 桌面端：`npm --prefix desktop test` 通过
- [ ] 界面改动已遵循 [AGENTS.md](AGENTS.md) 中的组件与文案约定（如单选下拉使用 Base UI Combobox、侧栏使用 `SidebarProvider` 等）

## 截图或录屏（如涉及 UI 变更）/ Screenshots

<!-- 贴上前后对比截图 -->
