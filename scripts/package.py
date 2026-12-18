#!/usr/bin/env python3
"""Build and package OxideCode for the current OS, using only Python's stdlib."""
import argparse
import hashlib
import json
from pathlib import Path
import platform
import plistlib
import shutil
import subprocess
import tarfile
import zipfile

ROOT = Path(__file__).resolve().parents[1]


def package(no_build=False):
    if not no_build:
        subprocess.run(["cargo", "build", "--release", "--locked"], cwd=ROOT, check=True)
    metadata = json.loads(subprocess.check_output(
        ["cargo", "metadata", "--no-deps", "--format-version=1", "--locked"], cwd=ROOT))
    project = next(p for p in metadata["packages"] if p["name"] == "oxide-code")
    system = platform.system()
    os_name = {"Linux": "linux", "Darwin": "macos", "Windows": "windows"}[system]
    arch = {"AMD64": "x86_64", "aarch64": "arm64"}.get(platform.machine(), platform.machine())
    name = f"oxide-code-{project['version']}-{os_name}-{arch}"
    dist = ROOT / "dist"
    stage = dist / name
    # Delete only this script's own staging directory, never arbitrary paths.
    if stage.exists():
        shutil.rmtree(stage)
    stage.mkdir(parents=True)
    binary = "oxide-code.exe" if system == "Windows" else "oxide-code"
    source = Path(metadata["target_directory"]) / "release" / binary
    if not source.is_file():
        raise SystemExit(f"Release binary missing: {source}; run without --no-build")
    if system == "Darwin":
        contents = stage / "OxideCode.app" / "Contents"
        executable = contents / "MacOS" / binary
        executable.parent.mkdir(parents=True)
        with (contents / "Info.plist").open("wb") as f:
            plistlib.dump({
                "CFBundleName": "OxideCode", "CFBundleDisplayName": "OxideCode",
                "CFBundleExecutable": binary, "CFBundleIdentifier": "dev.oxidecode.editor",
                "CFBundleVersion": project["version"], "CFBundleShortVersionString": project["version"],
                "CFBundlePackageType": "APPL", "NSHighResolutionCapable": True,
            }, f)
    else:
        executable = stage / binary
    shutil.copy2(source, executable)
    executable.chmod(0o755)
    for file in ["README.md", "LICENSE", "THIRD_PARTY_NOTICES.md"]:
        shutil.copy2(ROOT / file, stage / file)
    if (ROOT / "HARDENING_REPORT.md").is_file():
        shutil.copy2(ROOT / "HARDENING_REPORT.md", stage / "HARDENING_REPORT.md")
    # Ship the written docs, not the marketing page, demo video or screenshots.
    shutil.copytree(
        ROOT / "docs",
        stage / "docs",
        ignore=shutil.ignore_patterns("showcase", "demo", "screenshots", ".taste-skill"),
    )
    licenses = stage / "licenses"
    licenses.mkdir()
    for source_file, target in [
        ("src/assets/codicon-LICENSE.txt", "codicons.txt"),
        ("src/assets/seti-LICENSE.txt", "seti.txt"),
        ("src/assets/vscode-themes/LICENSE.txt", "vscode-themes.txt"),
        ("vendor/egui_term/LICENSE", "egui-term.txt"),
        ("vendor/egui_term/UPSTREAM.md", "egui-term-UPSTREAM.md"),
        ("src/assets/vscode-themes/SOURCE.md", "vscode-themes-SOURCE.md"),
    ]:
        shutil.copy2(ROOT / source_file, licenses / target)
    if system == "Linux":
        shutil.copy2(ROOT / "packaging/oxide-code.desktop", stage)
        shutil.copy2(ROOT / "packaging/oxide-code.svg", stage)
    if system == "Windows":
        archive = dist / (name + ".zip")
        with zipfile.ZipFile(archive, "w", compression=zipfile.ZIP_DEFLATED) as f:
            for path in sorted(stage.rglob("*")):
                f.write(path, path.relative_to(dist))
    else:
        archive = dist / (name + ".tar.gz")
        with tarfile.open(archive, "w:gz") as f:
            f.add(stage, arcname=name)
    with archive.open("rb") as archive_file:
        digest = hashlib.file_digest(archive_file, "sha256").hexdigest()
    archive.with_name(archive.name + ".sha256").write_text(f"{digest}  {archive.name}\n")
    print(f"Binary:  {executable}")
    print(f"Package: {archive}")
    print(f"SHA-256: {digest}")
    return archive


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--no-build", action="store_true", help="Package the existing release binary")
    package(parser.parse_args().no_build)
