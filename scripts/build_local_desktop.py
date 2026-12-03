"""Build and verify the local macOS app before replacing the installed copy."""

import json
import os
import platform
import plistlib
import shutil
import subprocess
import sys
from datetime import datetime
from pathlib import Path
from tempfile import TemporaryDirectory, mkdtemp
from time import monotonic, sleep
from uuid import uuid4

ROOT = Path(__file__).resolve().parents[1]
INSTALL_DIR = Path("/Applications")
APP_NAME = "BUAA Learn.app"
IGNORED = shutil.ignore_patterns("node_modules", "__pycache__", ".DS_Store")


def run(*args, cwd=ROOT, env=None):
    subprocess.run(args, cwd=cwd, env=env, check=True)


def bundle_id(bundle):
    with (bundle / "Contents/Info.plist").open("rb") as info:
        return plistlib.load(info)["CFBundleIdentifier"]


def verify_target(target, expected_id):
    if target.is_symlink() or (target.exists() and bundle_id(target) != expected_id):
        raise RuntimeError(f"安装位置不是预期的 BUAA Learn 应用：{target}")


def running_apps(expected_id, quit_apps=False):
    # Send a normal quit request to the running applications with this exact bundle ID.
    result = subprocess.run(
        ["/usr/bin/osascript", "-l", "JavaScript", "-e", """
        function run(args) {
            ObjC.import('AppKit');
            const apps = $.NSRunningApplication.runningApplicationsWithBundleIdentifier(args[0]);
            const names = [];
            for (let i = 0; i < Number(apps.count); i++) {
                const app = apps.objectAtIndex(i);
                names.push(ObjC.unwrap(app.bundleURL.path));
                if (args[1] === 'quit') void app.terminate;
            }
            return JSON.stringify(names);
        }
        """, expected_id, "quit" if quit_apps else "list"],
        check=True, capture_output=True, text=True,
    )
    return json.loads(result.stdout)


def quit_running_apps(expected_id):
    if not running_apps(expected_id, quit_apps=True):
        return
    deadline = monotonic() + 30
    while running_apps(expected_id):
        if monotonic() >= deadline:
            raise RuntimeError("BUAA Learn 尚未退出，请关闭应用后再运行构建命令。")
        sleep(0.5)


def replace_installation(candidate, target, backup, trash_path):
    had_previous = target.exists()
    if had_previous:
        target.rename(backup)
    try:
        candidate.rename(target)
    except BaseException:
        if had_previous:
            backup.rename(target)
        raise
    if had_previous:
        try:
            backup.rename(trash_path)
        except BaseException:
            target.rename(candidate)
            backup.rename(target)
            raise


def install_verified_bundle(app, target, expected_id):
    if bundle_id(app) != expected_id:
        raise RuntimeError("新版应用的标识与项目配置不一致")
    verify_target(target, expected_id)
    trash = Path.home() / ".Trash"
    trash.mkdir(mode=0o700, exist_ok=True)
    stamp = datetime.now().strftime("%Y%m%d-%H%M%S")
    retired = trash / f"BUAA Learn ({stamp}-{uuid4().hex[:8]}).app"
    staging = Path(mkdtemp(prefix=".buaa-install-", dir=target.parent))
    candidate = staging / APP_NAME
    backup = staging / "previous.app"
    try:
        run("/usr/bin/ditto", app, candidate)
        quit_running_apps(expected_id)
        verify_target(target, expected_id)
        replace_installation(candidate, target, backup, retired)
    finally:
        if backup.exists():
            print(f"旧应用恢复路径：{backup}", file=sys.stderr)
        else:
            shutil.rmtree(staging)
    print(f"已安装：{target}")
    if retired.exists():
        print(f"旧版应用已移至废纸篓：{retired}")


def build(stage):
    for name in ("buaa_agent", "frontend", "desktop", "pi-runtime"):
        shutil.copytree(ROOT / name, stage / name, ignore=IGNORED)
    (stage / "scripts").mkdir()
    for name in ("build_desktop_backend.py", "smoke_desktop_backend.py", "smoke_desktop_app.py"):
        shutil.copy2(ROOT / "scripts" / name, stage / "scripts" / name)
    for name in ("LICENSE", "THIRD_PARTY_NOTICES.md"):
        shutil.copy2(ROOT / name, stage / name)
    for name, marker in (("frontend", "esbuild/package.json"), ("desktop", "electron/dist/Electron.app")):
        modules = ROOT / name / "node_modules"
        if not (modules / marker).exists():
            run("npm", "ci", cwd=ROOT / name)
        (stage / name / "node_modules").symlink_to(modules, target_is_directory=True)
    run("npm", "ci", "--ignore-scripts", "--no-audit", "--no-fund", cwd=stage / "pi-runtime")
    run("npm", "run", "build", "--", "--desktop-only", cwd=stage / "frontend")
    env = {**os.environ, "PYTHONPATH": str(stage), "CSC_IDENTITY_AUTO_DISCOVERY": "false"}
    run(sys.executable, "scripts/build_desktop_backend.py", cwd=stage, env=env)
    run(sys.executable, "scripts/smoke_desktop_backend.py", cwd=stage, env=env)
    run("npm", "run", "pack", cwd=stage / "desktop", env=env)
    run(sys.executable, "scripts/smoke_desktop_app.py", cwd=stage, env=env)
    folder = "mac-arm64" if platform.machine() == "arm64" else "mac"
    return stage / "dist" / "desktop" / folder / APP_NAME


def main():
    if sys.platform != "darwin":
        raise SystemExit("此命令用于本机 macOS 构建和安装")
    target = INSTALL_DIR / APP_NAME
    config = json.loads((ROOT / "desktop/package.json").read_text(encoding="utf-8"))
    expected_id = config["build"]["appId"]
    verify_target(target, expected_id)
    if not os.access(INSTALL_DIR, os.W_OK):
        raise SystemExit(f"当前用户无法写入 {INSTALL_DIR}")
    scratch = ROOT / "build"
    scratch.mkdir(exist_ok=True)
    with TemporaryDirectory(prefix="local-desktop-", dir=scratch) as directory:
        install_verified_bundle(build(Path(directory)), target, expected_id)


if __name__ == "__main__":
    main()
