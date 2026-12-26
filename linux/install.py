#!/usr/bin/env python3
"""Install or remove Packet for the current Linux desktop user."""

import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from contextlib import ExitStack


ROOT = Path(__file__).resolve().parents[1]
DESIGN = ROOT / "packet-handoff/source/design-system"


def build():
    # Ask Cargo for the actual executable, including custom target directories.
    result = subprocess.run(
        ["cargo", "build", "--release", "--locked", "--bin", "packet",
         "--message-format=json-render-diagnostics"],
        cwd=ROOT, stdout=subprocess.PIPE, check=True,
    )
    for line in result.stdout.splitlines():
        artifact = json.loads(line)
        if artifact.get("executable") and artifact["target"]["name"] == "packet":
            return Path(artifact["executable"])
    raise SystemExit("Cargo did not produce a Packet executable.")


def launcher(binary):
    # Exec has two escaping layers: argument quoting, then desktop entry strings.
    path = str(binary)
    if any(c in path for c in "\r\n\t"):
        raise SystemExit("Cannot use a control character in the launcher path.")
    if not re.fullmatch(r"[\w./-]+", path):
        quoted = "".join("\\" + c if c in '\\`"$' else c for c in path)
        path = '"' + quoted.replace("\\", "\\\\").replace("%", "%%") + '"'
    template = (ROOT / "linux/Packet.desktop").read_text(encoding="utf-8")
    return template.replace("Exec=packet", f"Exec={path}").encode()


def digest(path):
    checksum = hashlib.sha256()
    with path.open("rb") as source:
        for chunk in iter(lambda: source.read(1024 * 1024), b""):
            checksum.update(chunk)
    return checksum.hexdigest()


def check_files(files, manifest):
    if manifest.is_symlink():
        raise SystemExit(f"Refusing to use a symbolic link: {manifest}")
    previous = {}
    if manifest.exists():
        previous = json.loads(manifest.read_text())
        if not isinstance(previous, dict) or set(previous) != set(map(str, files)):
            raise SystemExit(f"Unrecognized installation: {manifest}")

    # Only operate on known destinations, never paths supplied by the manifest.
    for path in files:
        if path.is_symlink():
            raise SystemExit(f"Refusing to replace a symbolic link: {path}")
        if path.exists() and (not path.is_file() or previous.get(str(path)) != digest(path)):
            raise SystemExit(f"Unmanaged or modified file: {path}\nMove it aside and retry.")


def publish(files, binary, manifest):
    # Stage beside each destination so upgrading a running binary is safe.
    with ExitStack() as stack:
        staged = {}
        for path in [*files, manifest]:
            path.parent.mkdir(parents=True, exist_ok=True)
            with tempfile.NamedTemporaryFile(dir=path.parent, prefix=".packet-", delete=False) as f:
                temp = Path(f.name)
                stack.callback(temp.unlink, missing_ok=True)
                if path == manifest:
                    hashes = {str(dest): digest(src) for dest, src in staged.items()}
                    f.write((json.dumps(hashes, indent=2) + "\n").encode())
                elif isinstance(files[path], bytes):
                    f.write(files[path])
                else:
                    with files[path].open("rb") as source:
                        shutil.copyfileobj(source, f)
            temp.chmod(0o755 if path == binary else 0o644)
            staged[path] = temp
        check_files(files, manifest)
        for path, temp in staged.items():
            temp.replace(path)


def desktop_assets(data):
    docs = data / "doc/packet"
    return {
        docs / "Inter-OFL.txt": DESIGN / "fonts/Inter-OFL.txt",
        docs / "JetBrains-Mono-LICENSE.txt": DESIGN / "fonts/JetBrains-Mono-LICENSE.txt",
        docs / "Material-Symbols-LICENSE.txt": DESIGN / "icons/LICENSE.txt",
        docs / "schemas-LICENSE.txt": ROOT / "crates/packet-services/schemas/LICENSE",
        data / "icons/hicolor/scalable/apps/Packet.svg": DESIGN / "brand/app-icon.svg",
    }


def install(remove):
    home = Path.home()
    if not home.is_absolute():
        raise SystemExit("HOME must be an absolute path.")
    data = Path(os.environ.get("XDG_DATA_HOME", ""))
    if not data.is_absolute():
        data = home / ".local/share"
    binary = home / ".local/bin/packet"
    theme = data / "icons/hicolor"
    desktop = data / "applications/Packet.desktop"
    docs = data / "doc/packet"
    manifest = docs / "installation.json"
    if remove and not manifest.exists() and not manifest.is_symlink():
        print("No local Packet installation found.")
        return
    files = {binary: None, **desktop_assets(data), desktop: None}
    if remove:
        check_files(files, manifest)
        for path in reversed(files):
            path.unlink(missing_ok=True)
        manifest.unlink()
        if not any(docs.iterdir()):
            docs.rmdir()
        print("Removed Packet. Your workspace and credentials are unchanged.")
    else:
        files[desktop] = launcher(binary)
        files[binary] = build()
        publish(files, binary, manifest)
        print(f"Installed {binary}. Open Packet from the applications menu.")

    if theme.is_dir():
        # Icon theme lookups use the top-level directory's modification time.
        os.utime(theme)
        if (theme / "icon-theme.cache").exists() and shutil.which("gtk-update-icon-cache"):
            subprocess.run(["gtk-update-icon-cache", "-qtf", theme])


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--uninstall", action="store_true", help="keep the workspace and credentials")
    args = parser.parse_args()
    if sys.platform != "linux" or os.geteuid() == 0:
        parser.error("Run as your normal Linux desktop user, without sudo.")
    try:
        install(args.uninstall)
    except (OSError, ValueError, subprocess.CalledProcessError) as error:
        sys.exit(str(error))
