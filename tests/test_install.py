"""Exercise installation offline with release archives and a stub downloader."""

import hashlib
import io
import os
from pathlib import Path
import subprocess
import tarfile
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[1]
RELEASES = "https://github.com/Pascal-Research-Inc/pascal-cli/releases"
PLATFORMS = [
    ("Darwin", "arm64", "aarch64-apple-darwin"),
    ("Darwin", "x86_64", "x86_64-apple-darwin"),
    ("Linux", "aarch64", "aarch64-unknown-linux-musl"),
    ("Linux", "x86_64", "x86_64-unknown-linux-musl"),
]


class InstallTests(unittest.TestCase):
    def setUp(self):
        temporary = tempfile.TemporaryDirectory()
        self.addCleanup(temporary.cleanup)
        self.root = Path(temporary.name)
        self.assets = self.root / "assets"
        self.assets.mkdir()
        self.destination = self.root / "install directory"
        self.log = self.root / "requests"
        checksums = []
        for _, _, target in PLATFORMS:
            asset = self.assets / f"pascal-{target}.tar.gz"
            with tarfile.open(asset, "w:gz") as archive:
                binary = b"#!/bin/sh\nprintf 'pascal 0.1.0\\n'\n"
                entry = tarfile.TarInfo("pascal")
                entry.size = len(binary)
                archive.addfile(entry, io.BytesIO(binary))
            checksums.append(f"{hashlib.sha256(asset.read_bytes()).hexdigest()}  {asset.name}\n")
        (self.assets / "SHA256SUMS").write_text("".join(checksums))

        shims = self.root / "shims"
        shims.mkdir()
        curl = shims / "curl"
        curl.write_text("""#!/usr/bin/env python3
import os
from pathlib import Path
import shutil
import sys

args = sys.argv[1:]
url = args[-1]
with Path(os.environ['INSTALL_LOG']).open('a') as log:
    log.write(url + '\\n')
if url.endswith('/latest'):
    print(url.removesuffix('/latest') + '/tag/v0.1.0', end='')
else:
    source = Path(os.environ['INSTALL_FIXTURES']) / url.rsplit('/', 1)[-1]
    if not source.is_file():
        sys.exit(22)
    shutil.copyfile(source, args[args.index('-o') + 1])
""")
        curl.chmod(0o755)
        uname = shims / "uname"
        uname.write_text("""#!/bin/sh
case "$1" in
    -s) printf '%s\\n' "$TEST_OS" ;;
    -m) printf '%s\\n' "$TEST_ARCH" ;;
esac
""")
        uname.chmod(0o755)
        self.env = os.environ | {
            "PATH": f"{shims}{os.pathsep}{os.environ['PATH']}",
            "PASCAL_INSTALL_DIR": str(self.destination),
            "INSTALL_FIXTURES": str(self.assets),
            "INSTALL_LOG": str(self.log),
            "TEST_OS": "Linux",
            "TEST_ARCH": "x86_64",
        }

    def install(self, *args):
        return subprocess.run(
            ["sh", str(ROOT / "install.sh"), *args],
            env=self.env, capture_output=True, text=True,
        )

    def test_supported_platforms_and_version_pinning(self):
        for system, architecture, target in PLATFORMS:
            with self.subTest(target=target):
                self.env.update(TEST_OS=system, TEST_ARCH=architecture)
                result = self.install("v0.1.0")
                self.assertEqual(result.returncode, 0, result.stderr)
                self.assertIn(f"{RELEASES}/download/v0.1.0/pascal-{target}.tar.gz", self.log.read_text())
                version = subprocess.check_output([self.destination / "pascal"], text=True)
                self.assertEqual(version, "pascal 0.1.0\n")
        self.assertNotIn(f"{RELEASES}/latest", self.log.read_text())

    def test_latest_is_resolved_once(self):
        result = self.install()
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(self.log.read_text().splitlines(), [
            f"{RELEASES}/latest",
            f"{RELEASES}/download/v0.1.0/pascal-x86_64-unknown-linux-musl.tar.gz",
            f"{RELEASES}/download/v0.1.0/SHA256SUMS",
        ])

    def test_bad_or_missing_checksum_preserves_existing_installation(self):
        self.destination.mkdir()
        binary = self.destination / "pascal"
        binary.write_text("existing installation")
        for manifest in [f"{'0' * 64}  pascal-x86_64-unknown-linux-musl.tar.gz\n", ""]:
            with self.subTest(manifest=manifest):
                (self.assets / "SHA256SUMS").write_text(manifest)
                self.assertNotEqual(self.install("v0.1.0").returncode, 0)
                self.assertEqual(binary.read_text(), "existing installation")

    def test_download_failure_does_not_install(self):
        (self.assets / "pascal-x86_64-unknown-linux-musl.tar.gz").unlink()
        self.assertNotEqual(self.install("v0.1.0").returncode, 0)
        self.assertFalse((self.destination / "pascal").exists())

    def test_unsupported_platform_makes_no_requests(self):
        self.env["TEST_OS"] = "Windows"
        self.assertNotEqual(self.install().returncode, 0)
        self.assertFalse(self.log.exists())


if __name__ == "__main__":
    unittest.main()
