import json
import shutil
import subprocess
from pathlib import Path

import pytest

from scripts import ci_plan, release_version


@pytest.mark.parametrize("path,tauri", [
    ("docs/desktop.md", False),
    ("frontend/src/features/courses/index.ts", True),
    ("frontend/src/shared/ui/input.tsx", True),
    ("native/cli/src/mcp.rs", True),
    ("native/cli/Cargo.toml", True),
    ("native/core/src/lib.rs", True),
    ("src-tauri/tauri.conf.json", True),
    ("scripts/setup_android_ci.sh", True),
    (".github/workflows/tauri-cross-platform.yml", True),
])
def test_plan(path, tauri):
    assert ci_plan.checks([path]) == {"tauri": tauri}


def test_release_preparation_and_trigger(tmp_path, monkeypatch):
    for path in ("src-tauri/tauri.conf.json", "src-tauri/Cargo.toml", "src-tauri/Cargo.lock",
                 "native/cli/Cargo.toml", "native/cli/Cargo.lock",
                 "CHANGELOG.md", "README.md", "README.zh-CN.md",
                 "docs/getting-started.md", "landing/index.html"):
        target = tmp_path / path
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(path, target)
    monkeypatch.chdir(tmp_path)
    old = json.loads(release_version.CONFIG.read_text())["version"]
    future = f"{int(old.split('.')[0]) + 1}.0.0"
    monkeypatch.setattr(subprocess, "check_output", lambda *a, **k: "fix: example (#23)\n")
    release_version.prepare(future)
    assert release_version.check_version_change(old) == future
    assert release_version.check_version_change(future) == ""
    assert f"## [{future}]" in release_version.CHANGELOG.read_text()
    assert f"desktop-v{future}/BUAA-Learn-{future}" in Path("landing/index.html").read_text()

    def git(args):
        if args[1] == "diff":
            return b"src-tauri/tauri.conf.json\0"
        return json.dumps({"version": old}).encode()

    monkeypatch.setattr(subprocess, "check_output", git)
    monkeypatch.setenv("GITHUB_EVENT_PATH", "event.json")
    monkeypatch.setenv("GITHUB_OUTPUT", "output")
    monkeypatch.setenv("GITHUB_STEP_SUMMARY", "summary")
    monkeypatch.setenv("GITHUB_REPOSITORY", "owner/repo")
    pr = {"base": {"ref": "main", "sha": "base"},
          "head": {"ref": "dev", "repo": {"full_name": "owner/repo"}}}
    Path("event.json").write_text(json.dumps({"pull_request": pr}))
    ci_plan.main()
    assert Path("output").read_text().splitlines() == ["tauri=true", "release="]
    pr["head"]["repo"]["full_name"] = "fork/repo"
    Path("event.json").write_text(json.dumps({"pull_request": pr}))
    with pytest.raises(SystemExit, match="dev"):
        ci_plan.main()
    Path("event.json").write_text(json.dumps({"before": "base"}))
    ci_plan.main()
    assert Path("output").read_text().endswith(f"release={future}\n")
    for path in (Path("native/cli/Cargo.toml"), Path("native/cli/Cargo.lock")):
        prepared = path.read_text()
        marker = f'name = "buaa-learn-cli"\nversion = "{future}"'
        assert marker in prepared
        path.write_text(prepared.replace(marker, marker.replace(future, old)))
        with pytest.raises(ValueError, match="mismatch"):
            release_version.check_version_change(old)
        path.write_text(prepared)
    release_version.MANIFEST.write_text('[package]\nversion = "0.0.1"')
    with pytest.raises(ValueError, match="mismatch"):
        ci_plan.main()
    with pytest.raises(ValueError, match="increase"):
        release_version.prepare(old)
