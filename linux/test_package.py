"""Check the actual Debian archive without installing anything on the host."""

import gzip
import os
from pathlib import Path
import subprocess
import tempfile
import unittest

import install
import package


class DebianPackage(unittest.TestCase):
    def test_archive_matches_workspace_and_desktop_assets(self):
        number = package.version()
        archive = install.ROOT / f"target/debian/packet_{number}_amd64.deb"
        self.assertTrue(archive.is_file(), "Run python3 linux/package.py first")

        def field(name):
            return package.output("dpkg-deb", "--field", archive, name)

        self.assertEqual(field("Package"), "packet")
        self.assertEqual(field("Version"), number)
        self.assertEqual(field("Architecture"), "amd64")
        for dependency in ("libc6", "libxcb1", "libvulkan1", "libwayland-client0", "libfontconfig1"):
            self.assertIn(dependency, field("Depends"))

        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            subprocess.run(["dpkg-deb", "--extract", archive, root], check=True)
            data = root / "usr/share"
            binary = root / "usr/bin/packet"
            desktop = data / "applications/Packet.desktop"
            changelog = data / "doc/packet/changelog.gz"
            assets = install.desktop_assets(data)
            expected = {binary, desktop, changelog, data / "doc/packet/copyright", *assets}
            self.assertEqual({p for p in root.rglob("*") if not p.is_dir()}, expected)
            self.assertTrue(os.access(binary, os.X_OK))
            self.assertEqual(desktop.read_bytes(), install.launcher("/usr/bin/packet"))
            for path, source in assets.items():
                self.assertEqual(path.read_bytes(), source.read_bytes())
            log = gzip.decompress(changelog.read_bytes()).decode()
            self.assertTrue(log.startswith(f"packet ({number})"))
            notes = (install.ROOT / f"releases/v{number}.md").read_text()
            for line in notes.splitlines():
                if line.startswith("- "):
                    self.assertIn(line, log)


if __name__ == "__main__":
    unittest.main()
