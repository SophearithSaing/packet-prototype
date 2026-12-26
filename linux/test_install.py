"""Exercise the installer in temporary home directories without building Rust."""

import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest
from unittest.mock import patch

import install


class DesktopInstall(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory(prefix="Packet Test ")
        self.addCleanup(directory.cleanup)
        self.home = Path(directory.name)
        self.data = self.home / "custom data"
        self.binary = self.home / ".local/bin/packet"
        self.desktop = self.data / "applications/Packet.desktop"
        self.icon = self.data / "icons/hicolor/scalable/apps/Packet.svg"
        self.release = self.home / "release"
        self.release.write_bytes(b"version one")
        env = patch.dict(os.environ, HOME=str(self.home), XDG_DATA_HOME=str(self.data))
        env.start()
        self.addCleanup(env.stop)
        build = patch.object(install, "build", return_value=self.release)
        build.start()
        self.addCleanup(build.stop)

    def test_install_upgrade_and_remove_preserve_other_files(self):
        workspace = self.data / "packet/workspace.sqlite3"
        workspace.parent.mkdir(parents=True)
        workspace.write_bytes(b"saved requests")
        install.install(remove=False)
        self.assertTrue(os.access(self.binary, os.X_OK))
        self.assertEqual(self.binary.read_bytes(), b"version one")
        entry = self.desktop.read_text().splitlines()
        self.assertIn(f'Exec="{self.binary}"', entry)
        self.assertIn("StartupWMClass=Packet", entry)
        self.assertIn("Icon=Packet", entry)
        self.assertEqual(self.icon.read_bytes(), (install.DESIGN / "brand/app-icon.svg").read_bytes())
        if shutil.which("desktop-file-validate"):
            subprocess.run(["desktop-file-validate", self.desktop], check=True)

        note = self.data / "doc/packet/note"
        note.write_text("keep")
        self.release.write_bytes(b"version two")
        install.install(remove=False)
        self.assertEqual(self.binary.read_bytes(), b"version two")
        self.release.unlink()
        with self.assertRaises(FileNotFoundError):
            install.install(remove=False)
        self.assertEqual(self.binary.read_bytes(), b"version two")
        install.install(remove=True)
        install.install(remove=True)
        for path in (self.binary, self.icon, self.desktop):
            self.assertFalse(path.exists())
        self.assertEqual(workspace.read_bytes(), b"saved requests")
        self.assertEqual(note.read_text(), "keep")

    def test_unmanaged_and_modified_files_stop_the_whole_operation(self):
        self.desktop.parent.mkdir(parents=True)
        self.desktop.write_text("unrelated")
        with self.assertRaisesRegex(SystemExit, "Unmanaged"):
            install.install(remove=False)
        self.assertFalse(self.binary.exists())
        self.assertEqual(self.desktop.read_text(), "unrelated")
        self.desktop.unlink()
        install.install(remove=False)
        self.icon.write_text("edited")
        for remove in (False, True):
            with self.assertRaisesRegex(SystemExit, "modified"):
                install.install(remove=remove)
            self.assertEqual(self.icon.read_text(), "edited")
            self.assertTrue(self.binary.exists() and self.desktop.exists())

    def test_dangling_symlink_is_not_replaced(self):
        self.binary.parent.mkdir(parents=True)
        self.binary.symlink_to(self.home / "missing")
        with self.assertRaisesRegex(SystemExit, "symbolic link"):
            install.install(remove=False)
        self.assertTrue(self.binary.is_symlink())
        self.assertFalse(self.desktop.exists())


if __name__ == "__main__":
    unittest.main()
