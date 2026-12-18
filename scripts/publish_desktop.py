"""Publish four verified Tauri installers under the legacy desktop update tag."""
import base64
import hashlib
import json
import os
import re
import subprocess
import tomllib
from pathlib import Path

WORKFLOW = ".github/workflows/tauri-cross-platform.yml"
TARGETS = {
    "mac-arm64": ("macOS arm64 (Apple Silicon)", "dmg"),
    "mac-x64": ("macOS x64 (Intel)", "dmg"),
    "win-x64": ("Windows x64", "exe"),
    "android-arm64": ("Android arm64", "apk"),
}


def api(path):
    return json.loads(subprocess.check_output(["gh", "api", path], text=True))


def read_revision(repository, revision, path):
    item = api(f"repos/{repository}/contents/{path}?ref={revision}")
    return base64.b64decode(item["content"]).decode("utf-8")


def build_version(repository, revision):
    config = read_revision(repository, revision, "src-tauri/tauri.conf.json")
    manifest = read_revision(repository, revision, "src-tauri/Cargo.toml")
    version = json.loads(config)["version"]
    if not isinstance(version, str) or not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("Invalid Tauri version")
    if tomllib.loads(manifest)["package"]["version"] != version:
        raise ValueError("Version mismatch between tauri.conf.json and Cargo.toml")
    return version


def prepare_assets(root, version):
    installers = []
    for target, (_, extension) in TARGETS.items():
        directory = root / f"BUAA-Learn-tauri-{target}"
        matches = [p for p in directory.rglob(f"*.{extension}") if p.is_file()]
        if len(matches) != 1:
            raise ValueError(f"Expected exactly one {extension} installer for {target}")
        source = matches[0]
        if source.stat().st_size < 1_000_000:
            raise ValueError(f"Installer appears incomplete: {target}")
        installers.append((source, root / f"BUAA-Learn-{version}-{target}.{extension}"))

    lines = []
    assets = []
    for source, destination in installers:
        source.rename(destination)
        with destination.open("rb") as stream:
            digest = hashlib.file_digest(stream, "sha256").hexdigest()
        assets.append(destination)
        lines.append(f"{digest}  {destination.name}\n")
    checksums = root / "SHA256SUMS.txt"
    checksums.write_text("".join(lines), encoding="utf-8")
    return [*assets, checksums]


def release_notes(changelog, version, run):
    match = re.search(
        rf"^## \[{re.escape(version)}\][^\n]*\n(.*?)(?=^## |\Z)",
        changelog, re.MULTILINE | re.DOTALL,
    )
    if not match or not match[1].strip():
        raise ValueError(f"Missing CHANGELOG.md section for {version}")
    rows = [
        f"| {label} | `BUAA-Learn-{version}-{target}.{ext}` |"
        for target, (label, ext) in TARGETS.items()
    ]
    return "\n".join([
        match[1].strip(), "", "### 安装包", "",
        "| 系统 | 安装包 |", "| --- | --- |", *rows, "",
        "下载后请将安装包的 SHA-256 与 `SHA256SUMS.txt` 中对应文件的校验值核对。", "",
        f"[构建记录]({run['html_url']}) · 源码 `{run['head_sha']}`", "",
    ])


def main():
    repository = os.environ["GH_REPO"]
    run_id = int(os.environ["BUILD_RUN_ID"])
    run = api(f"repos/{repository}/actions/runs/{run_id}")
    if (run["repository"]["full_name"] != repository or run["path"] != WORKFLOW
            or run["status"] != "completed" or run["conclusion"] != "success"
            or (run.get("head_repository") or {}).get("full_name") != repository):
        raise ValueError("Expected a successful Tauri cross-platform build from this repository")
    revision = run["head_sha"]
    version = build_version(repository, revision)
    changelog = read_revision(repository, revision, "CHANGELOG.md")
    root = Path("release-assets")
    notes = root / "release-notes.md"
    notes.write_text(release_notes(changelog, version, run), encoding="utf-8")
    assets = prepare_assets(root, version)
    subprocess.run([
        "gh", "release", "create", f"desktop-v{version}", "--repo", repository,
        "--target", revision, "--title", f"BUAA Learn {version}",
        "--latest", "--notes-file", str(notes), *map(str, assets),
    ], check=True)


if __name__ == "__main__":
    main()
