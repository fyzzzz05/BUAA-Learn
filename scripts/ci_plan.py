"""Plan checks against the first parent of GitHub's PR merge or main merge."""
import json
import os
import subprocess
from fnmatch import fnmatchcase
from pathlib import Path

from scripts.release_version import check_version_change

TAURI = (
    "src-tauri/*", "native/core/*", "frontend/*", "buaa_agent/static/*",
    "scripts/setup_android_ci.sh", ".github/workflows/tauri-cross-platform.yml",
)
NATIVE = (
    "native/core/*", "native/windows/*", "native/macos-login/*",
    "frontend/src/apps/windows/*", "frontend/src/features/windows-workspace/*",
    "frontend/src/shared/*", "frontend/package*.json", "frontend/tsconfig.json",
    "frontend/build-windows.mjs", ".github/workflows/windows-native.yml",
)


def checks(paths):
    # fnmatchcase '*' includes '/', so directory patterns cover nested files.
    return {name: any(fnmatchcase(path, pattern) for path in paths for pattern in patterns)
            for name, patterns in (("tauri", TAURI), ("native", NATIVE))}


def main():
    event = json.loads(Path(os.environ["GITHUB_EVENT_PATH"]).read_text())
    pr = event.get("pull_request")
    if pr and pr["base"]["ref"] == "main" and (
        pr["head"]["ref"] != "dev" or pr["head"]["repo"]["full_name"] != os.environ["GITHUB_REPOSITORY"]
    ):
        raise SystemExit("Only this repository's dev branch may be merged into main")

    base = pr["base"]["sha"] if pr else event["before"]
    diff = subprocess.check_output(["git", "diff", "--no-renames", "--name-only", "-z", base, "HEAD"])
    paths = os.fsdecode(diff).split("\0")
    planned = checks(paths if pr else [])
    version = ""
    if "src-tauri/tauri.conf.json" in paths:
        previous = subprocess.check_output(["git", "show", f"{base}:src-tauri/tauri.conf.json"])
        version = check_version_change(json.loads(previous)["version"])
    with Path(os.environ["GITHUB_OUTPUT"]).open("a") as output:
        for job, enabled in planned.items():
            print(f"{job}={str(enabled).lower()}", file=output)
        print(f"release={version if not pr else ''}", file=output)
    if version:
        print(f"Release v{version} will run after merging to main", flush=True)
        with Path(os.environ["GITHUB_STEP_SUMMARY"]).open("a") as summary:
            print(f"合入 main 并通过 CI 后将自动发布 **v{version}**。", file=summary)


if __name__ == "__main__":
    main()
