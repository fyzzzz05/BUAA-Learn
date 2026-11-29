<p align="right"><a href="README.md">English</a> · 简体中文</p>

<p align="center">
  <img src="desktop/assets/icon.svg" alt="BUAA Learn 图标" width="84" height="84">
</p>

<h1 align="center">BUAA Learn</h1>

<p align="center"><strong>把课堂回放，变成跟得上复习节奏的学习空间</strong></p>

<p align="center">BUAA Learn 是北航学生的本地学习助手：同步课表、沉淀课堂时间轴、用课堂原文回答复习问题，一个应用里完成一节课的准备、学习和复盘。</p>

<p align="center">
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><strong>下载桌面版</strong></a> ·
  <a href="#-核心能力">核心能力</a> ·
  <a href="#-快速开始">快速开始</a> ·
  <a href="#-功能一览">功能一览</a> ·
  <a href="#-文档">文档</a>
</p>

<p align="center">
  <img src="docs/images/hero-overview.png" alt="BUAA Learn 的课程表视图，显示一周已同步的课程" width="880">
</p>

## ✨ 核心能力

BUAA Learn 把课表、回放、课件和复习笔记连成一条线，每节课都能沉淀成一份可检索、可核对原文的学习记录。

- **课堂时间轴** — 按讲授顺序把一节课拆成主题段落并标出时间范围，点开可跳转到回放对应时刻，也能直接核对课堂原文。
- **课程问答** — 针对一节课或同一门课已建立索引的多个课次提问，答案会附上课件页或字幕出处，方便回到原文核实。
- **作业与事项** — 从课堂里提取的作业、考试安排自动汇总到侧栏，可按课程查看截止日期和提交要求。
- **资料导出** — 笔记导出 Markdown，带时间戳的课堂原文导出 TXT，PPT 截图去重后导出 PDF，方便离线复习或归档。
- **课程自动化** — 为常用课程开启自动获取，新回放材料出现后按设定节奏自动生成笔记，不必每次手动触发。

## 🚀 快速开始

1. 在 [GitHub Releases](https://github.com/fyzzzz05/BUAA-Learn/releases) 下载对应的 macOS 或 Windows 安装包。
2. 用学校账号完成 SSO 登录，同步课表，打开一节有回放的课，获取材料。
3. 在「模型与设置」配置模型服务（服务地址、模型名称、API Key），回到课次点击「生成笔记」。

## 📖 功能一览

| 模块 | 能做什么 |
| --- | --- |
| 课程表 | 同步学校课表，按周或按课程回到任意一节课 |
| 课次工作区 | 回放、课堂原文、PPT 截图与时间轴笔记放在同一页 |
| 学习助手 | 对一节课或已索引的多个课次提问，答案附带出处 |
| 作业与事项 | 汇总各门课提取到的作业、截止日期和考试安排 |
| 模型与设置 | 配置模型服务，管理本地数据，查看诊断日志 |

## 📚 文档

| 想做什么 | 指南 |
| --- | --- |
| 安装、登录、配置模型或更新桌面版 | [桌面版入门](docs/getting-started.md) |
| 生成课堂笔记、导出材料或设置课程自动化 | [课堂学习指南](docs/course-workspace.md) |
| 导入课堂资料，体验带出处的课程问答 | [课程问答指南](docs/course-qa.md) |
| 从源码运行、修改前端或运行测试 | [本地开发指南](docs/development.md) |
| 构建和发布桌面安装包 | [桌面版构建](docs/desktop.md) |

## 🧱 技术栈

后端基于 FastAPI 和 pydantic-ai，登录与材料抓取使用 Playwright，桌面端用 Electron 打包；前端沿用 shadcn/ui 的 Base UI 组件库。完整的第三方依赖与许可证说明见 [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)。

## 📄 许可证

[MIT 许可](LICENSE)
