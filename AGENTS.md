# 项目界面约定

用户指定：今后所有新增或修改的下拉单选弹窗，统一使用 **shadcn/ui 的 Base UI Combobox**。

官方组件：https://ui.shadcn.com/docs/components/base/combobox

- 统一封装并复用该组件，课程、学习方式及后续新增的单选下拉均遵循此约定。
- 使用 Base UI 版本；保留其键盘操作、焦点管理、选中状态、搜索和空结果处理。
- 已通过 React islands 接入官方 Base UI Combobox 与 Sidebar；组件位于 frontend/src/shared/ui，来源记录在 frontend/shadcn-sources.json 与 frontend/sidebar-sources.json。
- 侧栏统一使用 SidebarProvider/Sidebar/SidebarTrigger，触发器位于顶栏左侧，不恢复旧 CSS 类控制的两套折叠按钮。

## UI 文案与布局

Avoid unnecessary secondary labels and descriptions. Let the layout do the explaining.

- 优先用布局、清晰的按钮和状态表达用途，避免重复副标题、操作教学和功能介绍。
- 保留影响用户判断的错误、材料缺失、费用和登录条件提示。
- 课次摘要统一使用「智学课堂速览」，材料已就绪但无智学摘要时展示简洁空态及可用视图切换/刷新入口，材料获取失败时展示错误原因与重试入口，不提供本地课堂时间轴生成入口。

- 课程自动化使用官方 Base UI Checkbox 的多课程列表；勾选先形成草稿，统一保存后生效。

## Git 分支与发布约定

- 所有功能开发与专项修复均从 `dev` 切出独立分支（`feat/...`、`fix/...`）。
- 开发与验证通过后推送特性分支并向 `dev` 发起 Pull Request，CI 通过后合入 `dev`。
- 阶段整合或发版时由 `dev` 向 `main` 发起 Pull Request，不在 `main` 上直接开发提交。
