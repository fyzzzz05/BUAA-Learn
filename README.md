<p align="right"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>

<p align="center">
  <img src="landing/images/icon.svg" alt="BUAA Learn" width="88" height="88">
</p>

<h1 align="center">BUAA Learn</h1>

<p align="center">
  <strong>A Local-First Academic Workbench &amp; Classroom AI Agent Built Exclusively for BUAA Students</strong>
</p>

<p align="center">
  <a href="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml"><img src="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><img src="https://img.shields.io/github/v/release/fyzzzz05/BUAA-Learn?label=release&color=266094" alt="Latest Release"></a>
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><img src="https://img.shields.io/badge/Website-Live%20Demo-E8A33D" alt="Website & Interactive Demo"></a>
  <a href="https://github.com/fyzzzz05/BUAA-Learn/issues/112"><img src="https://img.shields.io/badge/QQ%20Group-1138953279-12B7F5?logo=tencentqq&logoColor=white" alt="QQ Group"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2f7d4d" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows%20%7C%20Android-5c6674" alt="macOS, Windows & Android">
</p>

<p align="center">
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><strong>🌐 Website &amp; Interactive Demo</strong></a> ·
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><strong>⬇️ Download App</strong></a> ·
  <a href="https://github.com/fyzzzz05/BUAA-Learn/issues/112"><strong>💬 QQ Group</strong></a> ·
  <a href="#-why-buaa-learn">Why BUAA Learn</a> ·
  <a href="#-interface-tour">Interface Tour</a> ·
  <a href="#-quick-start">Quick Start</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

<p align="center">
  <img src="landing/images/hero-overview.png" alt="BUAA Learn Light Academic Workbench — Weekly Timetable" width="900">
</p>

---

## 🎯 Why BUAA Learn?

Most students end up juggling school SSO portals, 90-minute lecture replays, scattered slide decks, and generic chat AI windows that cannot read your actual classes. **BUAA Learn** unifies your BUAA timetable, Zhixue BUAA (智学北航) replays, smart summaries, slides, and assignments into one calm, local-first academic workbench.

### How It Differs from a General AI Agent

| Capability | General AI Chat | BUAA Learn |
| --- | --- | --- |
| **Ready without any API key** | Requires API keys & token spend before reading or exporting | **Zero-cost Zhixue BUAA smart briefs**, **one-click Course Pack export** (deduplicated slide PDFs / transcripts / summaries), and local rule-based classroom clue triage |
| **Classroom-aware Agent tools** | Generic text search or blind summarization | 6 built-in local read-only evidence tools (`get_lesson_brief`, `get_course_digest`, `get_course_deadlines`, etc.) backed by SQLite FTS5 & 7 interactive UI card types |
| **Trust & verification without noise** | Prone to hallucinations or walls of raw subtitle quotes | Every answer carries a **green Assurance Bar** (exact sources + indexed lecture coverage) and on-demand **Citation Drawers** jumping straight to playback timestamps |
| **Homework & exam clue tracking** | Forgotten inside 2-hour video replays | Extracts homework, exam, and schedule-change clues into the **Today Action Hub** for inline triage into todos or important notices |
| **Privacy & data ownership** | Cloud-hosted chat history | **100% Local-First**: native Tauri v2 + Rust loopback runtime; direct BUAA CAS sign-in (macOS uses session tokens only, Windows and Android can remember passwords on request); `0600` local key/data storage, zero telemetry |

---

## 🖼️ Interface Tour

<table>
  <tr>
    <td width="50%">
      <strong>📖 Lesson Workspace &amp; Dual-Source Timeline</strong><br>
      Scan every lecture via Zhixue BUAA smart briefs (free) or refined local AI timelines; verify exact quotes on demand.
      <br><br>
      <img src="landing/images/lesson-notes.png" alt="Lesson Workspace Timeline" width="100%">
    </td>
    <td width="50%">
      <strong>💬 BUAA Classroom Learning Assistant</strong><br>
      Start with 4 BUAA study scenarios, review answers with the green source assurance bar, and inspect slide/quote citations.
      <br><br>
      <img src="landing/images/lesson-assistant.png" alt="BUAA Classroom Learning Assistant" width="100%">
    </td>
  </tr>
  <tr>
    <td width="50%">
      <strong>⏱️ Course Automation</strong><br>
      Pick courses in a clean batch checklist to automatically fetch new replays and generate timelines on schedule.
      <br><br>
      <img src="landing/images/lesson-automations.png" alt="Course Automation" width="100%">
    </td>
    <td width="50%">
      <strong>✅ Assignments &amp; One-Click Exports</strong><br>
      Track homework and exam notices extracted from class, and export notes to Markdown, transcripts to TXT, or deduplicated slides to PDF.
      <br><br>
      <img src="landing/images/lesson-findings.png" alt="Assignments & Notices" width="100%">
    </td>
  </tr>
</table>

---

## ✨ Core Features

- **In-App BUAA SSO Login** — Direct BUAA CAS and SPOC sign-in with an in-form CAPTCHA and a WebView fallback for additional verification. macOS can resume a valid session without saving the password or accessing Keychain. Windows and Android offer optional password storage and auto-login.
- **Zero-API-Key AI Course Pack Export** — Concurrently caches lecture assets and exports **deduplicated Slide PDFs**, **verbatim transcripts**, and **Zhixue BUAA summaries** as per-lecture PDFs or multi-lecture ZIP bundles.
- **3-Block Today Action Hub & Focused Classroom Clues** — Surfaces Today's Classes, Due/Upcoming Todos, and Pending Clues (homework, exam, schedule changes) with optional LLM refinement and timestamp jump-to-video.
- **Native Rust Learning Assistant & Interactive UI Cards** — Direct OpenAI-compatible model support backed by local FTS5 full-text search, 6 read-only evidence tools, green assurance bars, and 7 interactive UI blocks.
- **WebVTT Fullscreen Subtitles & PPT Companion Audio** — Clean split Video & Transcript tabs with `/subtitles.vtt` fullscreen tracks and automatic teacher companion audio for silent PPT streams.
- **Tauri v2 Cross-Platform Native App** — Powered by `buaa-core` across **macOS (Apple Silicon & Intel)**, **Windows (x64)**, and **Android (arm64)** with mobile-adapted two-column course cards and `⌘K` global quick jump.

---

## 🚀 Quick Start

### Option 1: Download Native Installers (Recommended)

1. Download the `desktop-v0.4.4` build for your platform from [GitHub Releases](https://github.com/fyzzzz05/BUAA-Learn/releases):
   - **macOS (Apple Silicon)**: `BUAA-Learn-0.4.4-mac-arm64.dmg`
   - **macOS (Intel)**: `BUAA-Learn-0.4.4-mac-x64.dmg`
   - **Windows (64-bit)**: `BUAA-Learn-0.4.4-win-x64.exe`
   - **Android (arm64)**: `BUAA-Learn-0.4.4-android-arm64.apk`
2. Launch the app and sign in directly on the built-in BUAA login screen (on macOS, select Stay Signed In to resume a valid session) to sync your semester timetable.
3. Without configuring any API key, review clues on **Today**, inspect **Zhixue BUAA smart briefs**, watch fullscreen WebVTT replays, and export **AI Course Packs**.
4. *(Optional)* Add any OpenAI-compatible model endpoint (e.g. DeepSeek, Qwen, OpenAI, or local Ollama) in **Model & Settings** to unlock local AI timelines, clue refinement, and the Learning Assistant.

### Option 2: Run from Source (Tauri v2 + Rust)

Requires a **Rust toolchain** (`cargo`) and **Node.js 22+**.

```bash
git clone https://github.com/fyzzzz05/BUAA-Learn.git
cd BUAA-Learn

# 1. Build the React 19 frontend
npm --prefix frontend ci
npm --prefix frontend run build

# 2. Run Rust core & bridge tests
cargo test --locked --manifest-path native/core/Cargo.toml
cargo test --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol

# 3. Launch Tauri desktop dev preview
npx --yes @tauri-apps/cli@^2 dev
```

---

## 🔒 Privacy & Local-First Design

- **No backend relay**: All requests go directly from your machine to BUAA official portals and the model provider you configure.
- **Local storage only**: SQLite database, SSO sessions, downloaded materials, and API keys stay strictly on your local disk.
- **Hardened desktop boundaries**: In-app navigation is locked to the local service origin, external links enforce a strict HTTPS allowlist, and in-app updates verify official SHA-256 digests before launch.
- See [SECURITY.md](SECURITY.md) for full details and private vulnerability reporting.

---

## 📚 Documentation

| Topic | Document |
| --- | --- |
| Installing, signing in, model setup & desktop updates | [docs/getting-started.md](docs/getting-started.md) |
| Timelines, exports & course automation | [docs/course-workspace.md](docs/course-workspace.md) |
| Course Q&A & citation verification | [docs/course-qa.md](docs/course-qa.md) |
| Local development, frontend build & test suite | [docs/development.md](docs/development.md) |
| System architecture & storage layout | [docs/architecture.md](docs/architecture.md) |
| Packaging & releasing desktop installers | [docs/desktop.md](docs/desktop.md) |

---

## 🤝 Contributing

Contributions, bug reports, and classroom workflow ideas are warmly welcome!

- Read [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) before opening a PR.
- Join our [QQ Community Group (`1138953279`)](https://github.com/fyzzzz05/BUAA-Learn/issues/112) to discuss usage and share feedback.
- Use our structured [Bug Report](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=bug_report.yml) or [Feature Request](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=feature_request.yml) forms (you can copy sanitized diagnostics in one click from **Model & Settings**).
- Track release history in [CHANGELOG.md](CHANGELOG.md).

## 🧱 Tech Stack

- **Shell & Native Core**: Tauri v2, Rust (`buaa-core`), `axum`, `rusqlite` (SQLite FTS5), `reqwest` (`rustls-tls`)
- **Frontend**: React 19, TypeScript, Tailwind CSS v4, Motion, shadcn/ui (Base UI)
- **Packaging & Release**: GitHub Actions multi-platform CI (macOS arm64/x64 DMG, Windows x64 NSIS/MSI, Android arm64 APK)

Third-party licenses are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## 📄 License

Released under the [MIT License](LICENSE). Disclaimer: BUAA Learn is an independent, unofficial open-source project built by students for personal study convenience.
