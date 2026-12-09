<p align="right"><strong>English</strong> · <a href="README.zh-CN.md">简体中文</a></p>

<p align="center">
  <img src="desktop/assets/icon.svg" alt="BUAA Learn" width="88" height="88">
</p>

<h1 align="center">BUAA Learn</h1>

<p align="center">
  <strong>A Local-First Academic Workbench &amp; Classroom AI Agent Built Exclusively for BUAA Students</strong>
</p>

<p align="center">
  <a href="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml"><img src="https://github.com/fyzzzz05/BUAA-Learn/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><img src="https://img.shields.io/github/v/release/fyzzzz05/BUAA-Learn?label=release&color=266094" alt="Latest Release"></a>
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><img src="https://img.shields.io/badge/Website-Live%20Demo-E8A33D" alt="Website & Interactive Demo"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2f7d4d" alt="MIT License"></a>
  <img src="https://img.shields.io/badge/Platform-macOS%20%7C%20Windows-5c6674" alt="macOS & Windows">
</p>

<p align="center">
  <a href="https://fyzzzz05.github.io/BUAA-Learn/"><strong>🌐 Website &amp; Interactive Demo</strong></a> ·
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><strong>⬇️ Download Desktop App</strong></a> ·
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
| **Understanding every lecture at a glance** | Requires manual transcript copy-paste & burns tokens | **Zero-cost Zhixue BUAA smart briefs** (overview, keywords & chapters) surfaced directly in the lesson catalog & workspace |
| **Classroom-aware Agent tools** | Generic text search or blind summarization | Purpose-built BUAA tools: `get_lesson_brief`, `get_course_digest`, `get_course_deadlines`, falling back to verbatim transcript/slide inspection only when needed |
| **Trust & verification without noise** | Prone to hallucinations or walls of raw subtitle quotes | Every answer carries a **green Assurance Bar** (exact sources + indexed lecture coverage) and calm on-demand **Citation Drawers** |
| **Homework & exam tracking** | Forgotten inside 2-hour video replays | Automatically extracted into a course-filterable **Assignments & Notices** tracker with due dates |
| **Privacy & data ownership** | Cloud-hosted chat history | **100% Local-First**: runs on `127.0.0.1`, stores SQLite & API keys locally, zero telemetry, zero relay server |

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

- **Zero-Cost Zhixue BUAA Smart Briefs** — Automatically parses Zhixue BUAA's native overviews, keywords, key points, and chapter summaries so you can grasp any lecture immediately without paying for LLM tokens.
- **Calm, Dual-Source Lecture Timeline** — Switch smoothly between the official Zhixue brief and your locally generated timestamped timeline; raw transcripts stay tucked behind on-demand verification buttons.
- **Domain-Specific Classroom Agent** — Built-in `get_lesson_brief`, `get_course_digest`, and `get_course_deadlines` tools paired with 4 quick-start scenarios (Course Knowledge Map, Homework & Assessment Checklist, Latest Lecture 30s Brief, Pre-Exam Self-Quiz).
- **Verifiable & Reassuring Answers** — Transparent source badges, indexed vs. unindexed coverage counts, and an on-demand slide/quote citation drawer that jumps straight back to the lecture workspace.
- **Full-Lifecycle Study Exports** — Export Markdown notes, timestamped TXT transcripts, and deduplicated PDF slide decks for offline review.
- **Local-First & Cross-Platform** — Native installers for **macOS (Apple Silicon & Intel)** and **Windows (x64)** with built-in SHA-256 verified updates and `⌘K` global quick jump.

---

## 🚀 Quick Start

### Option 1: Desktop App (Recommended)

1. Download the installer for your platform from [GitHub Releases](https://github.com/fyzzzz05/BUAA-Learn/releases):
   - **macOS (Apple Silicon)**: `BUAA-Learn-*-mac-arm64.dmg`
   - **macOS (Intel)**: `BUAA-Learn-*-mac-x64.dmg`
   - **Windows (64-bit)**: `BUAA-Learn-*-win-x64.exe`
2. Sign in with your BUAA SSO account and sync your semester timetable.
3. Open any lecture with a replay and fetch materials to view its **Zhixue BUAA smart brief** right away (zero model cost).
4. *(Optional)* Add any OpenAI-compatible model endpoint (e.g. DeepSeek, Qwen, OpenAI, or local Ollama) in **Model & Settings** to generate local timelines and use the Learning Assistant.

### Option 2: Run from Source

Requires **Python 3.11+** and **Node.js 22+**.

```bash
git clone https://github.com/fyzzzz05/BUAA-Learn.git
cd BUAA-Learn

# 1. Install Python backend & optional replay dependencies
python3 -m venv .venv
source .venv/bin/activate
python -m pip install -e ".[dev,replay]"

# 2. Build the React 19 frontend
npm --prefix frontend ci
npm --prefix frontend run build -- --desktop-only

# 3. Launch local server at http://127.0.0.1:8765
python -m buaa_agent --port 8765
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
- Use our structured [Bug Report](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=bug_report.yml) or [Feature Request](https://github.com/fyzzzz05/BUAA-Learn/issues/new?template=feature_request.yml) forms (you can copy sanitized diagnostics in one click from **Model & Settings**).
- Track release history in [CHANGELOG.md](CHANGELOG.md).

## 🧱 Tech Stack

- **Backend**: Python, FastAPI, SQLite, Playwright, `pydantic-ai`
- **Frontend**: React 19, TypeScript, Tailwind CSS v4, Motion, shadcn/ui (Base UI)
- **Desktop**: Electron, PyInstaller, GitHub Actions multi-platform CI/CD

Third-party licenses are listed in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## 📄 License

Released under the [MIT License](LICENSE). Disclaimer: BUAA Learn is an independent, unofficial open-source project built by students for personal study convenience.
