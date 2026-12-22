# BUAA Learn 原生架构

Tauri 加载 `frontend/webview` 的 React 页面，Axum 在本机回环地址提供页面和 API。业务数据保存在本地 SQLite 和应用文件目录。学校接口与模型接口分别由 Rust 客户端访问。

[本地开发](development.md) · [跨平台构建](desktop.md)

## 模块边界

| 入口 | 职责 |
| --- | --- |
| `frontend/src/features/` | 课程与课表、课次工作台、学习空间、作业与事项、助手及设置。课次数据加载由 `useLessonWorkspace` 管理，媒体播放与截图由 `LessonMedia` 管理。 |
| `frontend/src/app/` | `api.ts` 处理本机请求和错误，`learningApi.ts` 定义课次与文件路径，`store.tsx` 管理账号、操作反馈和任务刷新。 |
| `src-tauri/src/bridge.rs` | 装配服务、注册路由、校验本机会话和写请求。HTTP 集成测试在 `bridge_tests.rs`。 |
| `account_service.rs`、`auth.rs` | 登录与退出、账号归属、会话续期、录播授权与失效处理。 |
| `catalogue_service.rs`、`sync_service.rs` | 按学期合并课表、按课次计算回放统计，调度课程同步和批量获取。 |
| `material_service.rs`、`material_cache.rs` | 统一课次材料的读取、获取、保存及后续事件。截图共用缓存目录、地址校验、下载重试和图像检查。 |
| `analysis_service.rs`、`clues_service.rs` | 时间轴笔记，作业和事项的原文依据、精修和用户确认。模型请求通过 `model_service.rs`，助手会话由 `assistant_service.rs` 管理。 |
| `file_service.rs` | 导出目录、文件标识、失败清理、下载和学习空间索引。课件、文本和资料包分别由 `lesson_slides.rs`、`lesson_service.rs`、`pack_service.rs` 生成。 |
| `job_service.rs`、`daily_service.rs` | 同步、课件和笔记任务共用状态更新与去重。定时检查和历史补齐通过同步服务发起，资料包分阶段进度由 `pack_pipeline.rs` 管理。 |
| `native/core/src/` | 数据规范化、笔记分析、证据验证、搜索、课件去重等核心逻辑。`store.rs` 管理连接与基础读写，`store/` 按材料、分析、查询和旧数据导入分开。 |

## 关键数据流

1. 进入课程时读取本地课次，按需同步目录。打开某节课优先复用已有材料。普通打开不会触发模型精修或生成笔记。
2. 单课刷新、批量获取和资料包补齐共用材料服务。新材料入库后可以触发线索精修。定时获取与历史补齐仅为已开启自动笔记的课程生成缺失笔记。手动重新整理可更新已有笔记。
3. 模型调用期间释放数据库锁。保存前检查账号、模型配置和材料摘要，事务内保留已确认的任务。用户从原话确认的作业与笔记重复时，界面优先显示用户记录，保留完成状态。
4. `GET /api/jobs` 返回当前账号所有活动任务和最近 30 条结束记录。原生版在任务进行期间轮询进度。新增或完成任务、账号切换、登录等待等情况会重新请求 `/api/state`。
5. 学习空间通过 `GET /api/library` 读取当前账号的文件记录，按不透明 ID 下载。它显示有本地索引的课件 PDF、资料包和导出的笔记及原文。相同课次的相同文本复用已有文件，课件保留当前导出的版本。文件被移走时显示缺失。应用不会扫描用户的下载目录。

![合成课程的学习空间](images/local-library.png)

## 验证

修改课次操作时，同时验证 React 发出的请求和原生路由。重点覆盖生成笔记、导出 TXT 与 Markdown、停止和恢复助手任务、课件与资料包下载、跨账号隔离及丢失文件恢复。运行命令见[本地开发指南](development.md)。

## 旧数据导入

桌面应用启动时，`src-tauri/src/migration.rs` 在本地库满足导入条件时复制旧版 SQLite 和 WAL 快照，通过 `native/core/src/store/legacy.rs` 单向导入，并记录完成标记。已有账号数据不会被覆盖。运行和构建应用都只需要当前技术栈。
