"""Prepare a release PR locally, and validate the same files in CI."""
import json
import re
import subprocess
import sys
import tomllib
from datetime import date
from pathlib import Path

CONFIG = Path("src-tauri/tauri.conf.json")
CHANGELOG = Path("CHANGELOG.md")
LOCK = Path("src-tauri/Cargo.lock")
MANIFEST = Path("src-tauri/Cargo.toml")
PACKAGES = (
    (MANIFEST, LOCK, "buaa-learn"),
    (Path("native/cli/Cargo.toml"), Path("native/cli/Cargo.lock"), "buaa-learn-cli"),
)


def semver(version):
    if not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version):
        raise ValueError(f"Expected a stable version X.Y.Z, got {version}")
    return tuple(map(int, version.split(".")))


def check_version_change(previous):
    version = json.loads(CONFIG.read_text())["version"]
    if version == previous:
        return ""
    if semver(version) <= semver(previous):
        raise ValueError(f"Version must increase from {previous}")
    for manifest, lock, name in PACKAGES:
        locked = [p["version"] for p in tomllib.loads(lock.read_text())["package"]
                  if p["name"] == name]
        if locked != [version] or tomllib.loads(manifest.read_text())["package"]["version"] != version:
            raise ValueError(f"Version mismatch in {manifest} or {lock}")
    notes = re.search(rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## |\Z)",
                      CHANGELOG.read_text(), re.M | re.S)
    if not notes or not notes[1].strip():
        raise ValueError(f"Missing CHANGELOG.md section for {version}")
    return version


def prepare(version):
    old = json.loads(CONFIG.read_text())["version"]
    if semver(version) <= semver(old):
        raise ValueError(f"Version must increase from {old}")
    edits = {}
    prefixes = {CONFIG: '"version": '}
    for manifest, lock, name in PACKAGES:
        prefixes[manifest] = 'version = '
        prefixes[lock] = f'name = "{name}"\nversion = '
    for path, prefix in prefixes.items():
        text = path.read_text()
        marker = f'{prefix}"{old}"'
        if text.count(marker) != 1:
            raise ValueError(f"Cannot identify {old} in {path}")
        edits[path] = text.replace(marker, f'{prefix}"{version}"')
    for name in ("README.md", "README.zh-CN.md", "docs/getting-started.md", "landing/index.html"):
        path = Path(name)
        edits[path] = re.sub(rf"(?<=v){re.escape(old)}\b|(?<=BUAA-Learn-){re.escape(old)}\b",
                             version, path.read_text())

    text = CHANGELOG.read_text()
    start = text.index("## [Unreleased]") + len("## [Unreleased]")
    end = text.index("\n## [", start)
    notes = text[start:end].strip()
    if not notes:
        log = subprocess.check_output(
            ["git", "log", "--no-merges", "--format=%s", f"v{old}..HEAD"], text=True
        )
        notes = "\n".join(f"- {title}" for title in log.splitlines() if title)
    if not notes or f"## [{version}]" in text:
        raise ValueError("No changes since previous version or duplicate changelog")
    edits[CHANGELOG] = f"{text[:start]}\n\n## [{version}] - {date.today()}\n\n{notes}\n{text[end:]}"
    for path, content in edits.items():
        path.write_text(content)
    check_version_change(old)


if __name__ == "__main__":
    prepare(sys.argv[1])
