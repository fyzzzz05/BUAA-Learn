<p align="right">English · <a href="README.zh-CN.md">简体中文</a></p>

<p align="center">
  <img src="desktop/assets/icon.svg" alt="BUAA Learn icon" width="84" height="84">
</p>

<h1 align="center">BUAA Learn</h1>

<p align="center"><strong>Turn lecture replays into a learning workspace you can actually keep up with</strong></p>

<p align="center">BUAA Learn is a local-first learning assistant for BUAA students: sync your timetable, turn a lecture replay into a timestamped timeline, and ask review questions that are answered straight from the lecture material — all in one app.</p>

<p align="center">
  <a href="https://github.com/fyzzzz05/BUAA-Learn/releases"><strong>Download Desktop App</strong></a> ·
  <a href="#-key-features">Key Features</a> ·
  <a href="#-get-started">Get Started</a> ·
  <a href="#-explore">Explore</a> ·
  <a href="#-documentation">Documentation</a>
</p>

<p align="center">
  <img src="docs/images/hero-overview.png" alt="BUAA Learn timetable view, showing a week of synced courses" width="880">
</p>

## ✨ Key Features

BUAA Learn connects your timetable, lecture replays, slides, and review notes into one thread, so every lecture becomes a searchable record you can verify against the source.

- **Lecture timeline** — splits a lecture into topic segments with time ranges in teaching order; jump straight to that moment in the replay or check it against the original transcript.
- **Course Q&A** — ask questions about one lecture, or across every lecture already indexed for a course; every answer links back to the slide or transcript it came from.
- **Assignments & to-dos** — assignments and exam notices extracted from lectures roll up into a sidebar you can filter by course, with due dates and submission requirements.
- **Exports** — notes export to Markdown, timestamped transcripts export to TXT, and deduplicated slide screenshots export to PDF for offline review or archiving.
- **Course automation** — turn on auto-fetch for the courses you follow closely; as soon as a new replay appears, notes are generated on your schedule, no manual trigger needed.

## 🚀 Get Started

1. Download the macOS or Windows installer from [GitHub Releases](https://github.com/fyzzzz05/BUAA-Learn/releases).
2. Sign in with your school SSO account, sync your timetable, open a lecture with a replay, and fetch its materials.
3. Configure a model service under **Model & Settings** (endpoint, model name, API key), then go back to the lecture and click **Generate Notes**.

## 🔎 Explore

| Area | What it contains |
| --- | --- |
| Timetable | Synced course schedule; jump into any lecture by week or by course |
| Lecture workspace | Replay, transcript, slide screenshots, and timeline notes on one page |
| Learning assistant | Ask questions about one lecture or across every indexed lecture, with cited sources |
| Assignments & to-dos | Assignments, deadlines, and exam notices rolled up across courses |
| Model & Settings | Configure the model service, manage local data, inspect diagnostic logs |

## 📖 Documentation

| What you want to do | Guide |
| --- | --- |
| Install, sign in, configure a model, or update the desktop app | [Getting Started](docs/getting-started.md) |
| Generate lecture notes, export materials, or set up course automation | [Course Workspace Guide](docs/course-workspace.md) |
| Import lecture materials and try source-linked course Q&A | [Course Q&A Guide](docs/course-qa.md) |
| Run from source, modify the frontend, or run tests | [Local Development Guide](docs/development.md) |
| Build and release the desktop installer | [Desktop Build](docs/desktop.md) |

*(Guides above are currently written in Chinese, for the BUAA student audience.)*

## 🧱 Tech Stack

The backend runs on FastAPI and pydantic-ai; sign-in and material fetching use Playwright; the desktop app is packaged with Electron. The frontend is built on shadcn/ui's Base UI components. Full third-party dependency and license details are in [THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md).

## 📄 License

[MIT](LICENSE)
