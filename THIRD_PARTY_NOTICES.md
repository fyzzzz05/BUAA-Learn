# Third-party assets and design reference

The application code is MIT licensed. Bundled third-party assets retain their own licenses.

| Resource | Version / source | License file |
|---|---|---|
| Lucide static icons | `lucide-static` 0.562.0, npm registry | `frontend/webview/icons/LICENSE` |
| Geist variable font, Latin subset | `@fontsource-variable/geist` 5.3.0 | `frontend/webview/fonts/geist-LICENSE` |
| Source Serif 4 variable fonts, regular and italic | google/fonts, ofl/sourceserif4 | `frontend/webview/fonts/source-serif-4-LICENSE` |
Chinese text uses the operating system's available sans/serif fonts. No proprietary font files are bundled.

Visual composition is adapted from the [official DeepTutor overview screenshot](https://deeptutor.info/screenshots/OVERVIEW.png). DeepTutor's name, illustrated mascot and logo are not used as this application's identity. BUAA Learn is an independent, unofficial project; no affiliation or endorsement is implied. The reference screenshot and private QA captures are not distributed as runtime assets.

## PDF export

The Rust core decodes PNG, JPEG and WebP slides with `image` (MIT OR Apache-2.0) and uses `flate2` (MIT OR Apache-2.0) for PDF compression. Dependency versions are recorded in `native/core/Cargo.lock` and `src-tauri/Cargo.lock`.

## Frontend components

The vendored shadcn/ui Base UI components are MIT licensed; see
`frontend/LICENSE-shadcn.txt` and `frontend/*-sources.json` for source URLs and
checksums. Runtime dependencies including React, Base UI, Lucide React, and Motion retain their own licenses; bundled JavaScript preserves available
license comments.

The screenshots in `docs/images/` were selected and supplied by the author
for the README. They are documentation illustrations, not a redistributable
course-material dataset. The MIT license applies to the application code and
does not replace rights in the classroom content depicted in those screenshots.
