import base64
import hashlib
import json
from pathlib import Path
from unittest.mock import Mock

import pytest

from scripts import publish_desktop as publish

REPO = "fyzzzz05/BUAA-Learn"
FILES = {
    "mac-arm64": "dmg/BUAA Learn_0.4.0_aarch64.dmg",
    "mac-x64": "dmg/BUAA Learn_0.4.0_x64.dmg",
    "win-x64": "nsis/BUAA Learn_0.4.0_x64-setup.exe",
    "android-arm64": "arm64.apk",
}


@pytest.fixture
def build(tmp_path, monkeypatch):
    monkeypatch.chdir(tmp_path)
    monkeypatch.setenv("GH_REPO", REPO)
    monkeypatch.setenv("BUILD_RUN_ID", "42")
    run = dict(repository={"full_name": REPO}, head_repository={"full_name": REPO},
               path=".github/workflows/tauri-cross-platform.yml", head_sha="abc",
               status="completed", conclusion="success", html_url="https://github.com/build")
    files = {
        "src-tauri/tauri.conf.json": json.dumps({"version": "0.4.0"}),
        "src-tauri/Cargo.toml": '[package]\nversion = "0.4.0"',
        "CHANGELOG.md": "## [0.5.0]\nfuture\n## [0.4.0] - date\n### Added\n亮点\n## [0.3.1]\nold",
    }

    def api(path):
        if path == f"repos/{REPO}/actions/runs/42":
            return run
        assert path.startswith(f"repos/{REPO}/contents/") and path.endswith("?ref=abc")
        key = path.split("/contents/")[1].split("?")[0]
        return {"content": base64.b64encode(files[key].encode())}

    command = Mock()
    monkeypatch.setattr(publish, "api", api)
    monkeypatch.setattr(publish.subprocess, "run", command)
    root = Path("release-assets")
    for index, (target, filename) in enumerate(FILES.items()):
        path = root / f"BUAA-Learn-tauri-{target}" / filename
        path.parent.mkdir(parents=True)
        path.write_bytes(bytes([index]) * 1_000_001)
    (root / "BUAA-Learn-tauri-win-x64/other.msi").touch()
    return run, files, command


def test_release_from_exact_revision(build):
    _, _, command = build
    publish.main()
    command.assert_called_once()
    args = command.call_args.args[0]
    assert args[:4] == ["gh", "release", "create", "desktop-v0.4.0"]
    assert args[args.index("--target") + 1] == "abc"
    notes = Path(args[args.index("--notes-file") + 1]).read_text()
    assert "### Added\n亮点" in notes and "future" not in notes and "old" not in notes
    assert "SHA-256" in notes and "Python" not in notes
    checksums = Path(args[-1])
    assert checksums.name == "SHA256SUMS.txt"
    lines = []
    for index, (target, filename) in enumerate(FILES.items()):
        name = f"BUAA-Learn-0.4.0-{target}{Path(filename).suffix}"
        path = checksums.parent / name
        assert str(path) in args and name in notes
        expected = bytes([index]) * 1_000_001
        assert path.read_bytes() == expected
        lines.append(f"{hashlib.sha256(expected).hexdigest()}  {name}")
    assert checksums.read_text().splitlines() == lines


@pytest.mark.parametrize("override", [
    {"path": ".github/workflows/desktop.yml"}, {"status": "in_progress"},
    {"conclusion": "failure"}, {"repository": {"full_name": "other"}},
    {"head_repository": {"full_name": "fork"}},
])
def test_wrong_build_rejected(build, override):
    run, _, command = build
    run.update(override)
    with pytest.raises(ValueError, match="Tauri cross-platform"):
        publish.main()
    command.assert_not_called()


@pytest.mark.parametrize("file,content,error", [
    ("src-tauri/Cargo.toml", '[package]\nversion="0.3.1"', "mismatch"),
    ("src-tauri/tauri.conf.json", '{"version":"0.4.0-beta"}', "Invalid"),
    ("CHANGELOG.md", "## [0.3.1]\nold", "Missing"),
])
def test_invalid_metadata(build, file, content, error):
    _, files, command = build
    files[file] = content
    with pytest.raises(ValueError, match=error):
        publish.main()
    command.assert_not_called()


@pytest.mark.parametrize("problem", ["missing", "duplicate", "truncated"])
def test_invalid_installer(build, problem):
    _, _, command = build
    path = Path("release-assets/BUAA-Learn-tauri-android-arm64/arm64.apk")
    if problem == "missing":
        path.unlink()
    elif problem == "duplicate":
        path.with_name("second.apk").touch()
    else:
        path.write_bytes(b"truncated")
    with pytest.raises(ValueError, match="android-arm64"):
        publish.main()
    command.assert_not_called()
