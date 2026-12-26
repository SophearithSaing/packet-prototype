#!/usr/bin/env python3
"""Build Packet's Debian package using the native Debian tools."""

import argparse
import gzip
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import time
from email.utils import formatdate

import install
from install import ROOT


def output(*args):
    return subprocess.check_output(args, cwd=ROOT, text=True).strip()


def version():
    metadata = json.loads(output("cargo", "metadata", "--no-deps", "--locked", "--format-version=1"))
    number = next(p["version"] for p in metadata["packages"] if p["name"] == "packet-app")
    if not re.fullmatch(r"\d+\.\d+\.\d+", number):
        raise SystemExit("Expected a stable major.minor.patch version.")
    return number


def check_release(tag):
    if output("git", "status", "--porcelain"):
        raise SystemExit("Commit or set aside local edits before publishing.")
    commit = output("git", "rev-parse", "HEAD")
    remote = output("gh", "api", f"repos/{{owner}}/{{repo}}/commits/{tag}", "--jq", ".sha")
    if remote != commit:
        raise SystemExit(f"GitHub tag {tag} does not match HEAD.")
    return commit


def release(number, notes):
    tag = f"v{number}"
    commit = check_release(tag)
    os.environ["SOURCE_DATE_EPOCH"] = output("git", "show", "-s", "--format=%ct", commit)
    archive = package(number, notes)
    subprocess.run([sys.executable, "linux/test_package.py"], cwd=ROOT, check=True)
    if check_release(tag) != commit:
        raise SystemExit("The release commit changed during the build.")
    subprocess.run(
        ["gh", "release", "create", tag, str(archive), "--verify-tag",
         "--title", f"Packet {tag}", "--notes-file", "-"],
        input=notes.encode(), cwd=ROOT, check=True,
    )


def package(number, notes):
    if output("dpkg", "--print-architecture") != "amd64":
        raise SystemExit("Build this package on an amd64 Debian or Ubuntu system.")
    executable = install.build()
    destination = ROOT / "target/debian"
    destination.mkdir(parents=True, exist_ok=True)
    archive = destination / f"packet_{number}_amd64.deb"
    with tempfile.TemporaryDirectory(dir=destination) as directory:
        work = Path(directory)
        debian = work / "debian"
        tree = debian / "packet"
        data = tree / "usr/share"
        binary = tree / "usr/bin/packet"
        desktop = data / "applications/Packet.desktop"
        for dest, src in {binary: executable, **install.desktop_assets(data)}.items():
            dest.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(src, dest)
            dest.chmod(0o755 if dest == binary else 0o644)
        desktop.parent.mkdir(parents=True)
        desktop.write_bytes(install.launcher("/usr/bin/packet"))
        subprocess.run(["desktop-file-validate", desktop], check=True)
        subprocess.run(["strip", "--strip-unneeded", binary], check=True)

        # Use the same version and release notes for dpkg and GitHub.
        control = (ROOT / "linux/debian/control").read_text()
        (debian / "control").write_text(control)
        maintainer = re.search(r"^Maintainer: (.+)$", control, re.MULTILINE)[1]
        date = formatdate(int(os.environ.get("SOURCE_DATE_EPOCH", time.time())))
        changes = "\n".join("  " + line.lstrip("# ") for line in notes.splitlines() if line)
        changelog = f"packet ({number}) stable; urgency=medium\n\n{changes}\n\n -- {maintainer}  {date}\n"
        (debian / "changelog").write_text(changelog)
        (data / "doc/packet/changelog.gz").write_bytes(gzip.compress(changelog.encode(), mtime=0))
        shutil.copyfile(ROOT / "linux/debian/copyright", data / "doc/packet/copyright")
        (tree / "DEBIAN").mkdir()
        subprocess.run(["dpkg-shlibdeps", binary], cwd=work, check=True)
        subprocess.run(["dpkg-gencontrol", "-Pdebian/packet"], cwd=work, check=True)
        built = work / archive.name
        subprocess.run(["dpkg-deb", "--root-owner-group", "--build", tree, built], check=True)
        built.replace(archive)
    return archive


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--publish", action="store_true", help="publish the tagged build on GitHub")
    args = parser.parse_args()
    os.umask(0o022)
    try:
        number = version()
        notes = (ROOT / f"releases/v{number}.md").read_text()
        if args.publish:
            release(number, notes)
        else:
            print(package(number, notes))
    except (OSError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
