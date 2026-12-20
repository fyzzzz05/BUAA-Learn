import json
import shutil
import subprocess
from pathlib import Path

import pytest

from scripts import ci_plan, release_version


@pytest.mark.parametrize("path,tauri,native", [
    ("docs/desktop.md", False, False),
    ("frontend/src/course/index.ts", True, False),
    ("frontend/src/shared/ui/input.tsx", True, True),
    ("native/core/src/lib.rs", True, True),
    ("native/windows/test.cs", False, True),
    ("src-tauri/tauri.conf.json", True, False),
    ("scripts/setup_android_ci.sh", True, False),
    (".github/workflows/windows-native.yml", False, True),
])
def test_plan(path, tauri, native):
    assert ci_plan.checks([path]) == {"tauri": tauri, "native": native}


def test_release_preparation_and_trigger(tmp_path, monkeypatch):
    for path in ("src-tauri/tauri.conf.json", "src-tauri/Cargo.toml", "src-tauri/Cargo.lock",
                 "pyproject.toml", "CHANGELOG.md", "README.md", "README.zh-CN.md",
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
    assert Path("output").read_text().splitlines() == ["tauri=true", "native=false", "release="]
    pr["head"]["repo"]["full_name"] = "fork/repo"
    Path("event.json").write_text(json.dumps({"pull_request": pr}))
    with pytest.raises(SystemExit, match="dev"):
        ci_plan.main()
    Path("event.json").write_text(json.dumps({"before": "base"}))
    ci_plan.main()
    assert Path("output").read_text().endswith(f"release={future}\n")
    release_version.PROJECT.write_text('[project]\nversion = "0.0.1"')
    with pytest.raises(ValueError, match="mismatch"):
        ci_plan.main()
    with pytest.raises(ValueError, match="increase"):
        release_version.prepare(old)
