# Security Policy

## 隐私与本地优先承诺 / Local-First Security Model

**BUAA Learn** 是一款本地优先（Local-First）的非官方学习工具：

- **零中转服务器**：应用仅在你的本机运行本地服务（`127.0.0.1`），直接与学校官方平台（`classroom.msa.buaa.edu.cn` / `resource.msa.buaa.edu.cn`）以及你自行配置的模型服务通信，不存在任何第三方数据收集或遥测。
- **凭据仅留本机**：SSO 会话状态、同步的课表与课堂资料、以及你的模型 API Key 仅存储在本地应用数据目录中。
- **桌面端安全边界**：桌面端严格限制应用内导航仅允许访问当前本机服务源，外链仅放行白名单 HTTPS 域名，且安装包自动更新强制校验官方 SHA-256 摘要。

## 支持的版本 / Supported Versions

| Version | Supported |
| --- | --- |
| 0.3.x | ✅ |
| < 0.3.0 | ❌ |

## 报告安全漏洞 / Reporting a Vulnerability

如果你发现了涉及认证隔离、本地凭据泄露、远程代码执行、桌面端导航/更新校验绕过等安全问题，**请不要在公开 Issue 中披露细节**。

请通过 GitHub 的私密渠道提交：
- 前往 [Security Advisories](https://github.com/fyzzzz05/BUAA-Learn/security/advisories/new) 创建私密安全报告。

我们会在收到报告后尽快确认影响范围、协调修复，并在发布补丁后致谢报告者。
