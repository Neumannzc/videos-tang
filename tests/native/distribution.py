"""Small offline packaging invariants shared by installation and clean builds."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

from build_clean import files
from verify_release import application_checksums, application_files, digest
from version_data import VERSION


class Distribution(unittest.TestCase):
    def test_retained_releases_need_separate_valid_manifests(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            for version in (VERSION, '1.4.0'):
                lines = []
                for name in application_files(version):
                    path = root/name
                    path.write_text(name)
                    lines.append(f'{digest(path)}  {name}\n')
                if version == VERSION:
                    (root/'SHA256SUMS').write_text(''.join(lines))
                else:
                    with self.assertRaises(AssertionError):
                        application_checksums(root)
                    (root/f'SHA256SUMS-{version}').write_text(''.join(lines))
            self.assertEqual(set(application_checksums(root)), set(application_files(VERSION)))
            (root/application_files('1.4.0')[0]).write_bytes(b'changed')
            with self.assertRaises(AssertionError):
                application_checksums(root)

    def test_optimized_standalone_tools_stop_before_using_devices(self):
        for module in ('studio_voice', 'ui', 'editor_perf'):
            with self.subTest(module=module):
                result = subprocess.run(
                    [sys.executable, '-O', '-B', '-c', f'import {module}'],
                    cwd=Path(__file__).parent, env={'LANG': 'C.UTF-8'},
                    capture_output=True, text=True, timeout=10,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn('需要启用断言', result.stderr)

    def test_offline_site_rejects_wrong_engine_before_launch(self):
        import sites
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            with patch.object(sites, 'BIN', base), patch.object(sites, 'Service') as service:
                for engine in (b'release', b'TANG_TEST_PLATFORM',
                               b'TANG_TEST_PLATFORM network disabled during platform regression'):
                    (base / 'tangd').write_bytes(engine)
                    with self.assertRaisesRegex(SystemExit, '专用离线验收引擎'):
                        with sites.site():
                            self.fail('unexpected access to a site fixture')
                    service.assert_not_called()

    def test_source_allowlist(self):
        full = set(files())
        web = set(files(web_only=True))
        self.assertTrue(web < full)
        self.assertFalse(any(p.parts[0] in {"tests", "node_modules", "release", "output"} for p in full))
        for p in ["packages/core/provider-presets.json", "packages/studio/regions.ts",
                  "apps/desktop/renderer/studio/voice-input.js"]:
            self.assertIn(Path(p), web)

    def test_manifest(self):
        with tempfile.TemporaryDirectory() as tmp:
            base = Path(tmp)
            manifest = base / "SHA256SUMS"
            lines = []
            for suffix in ["amd64.deb", "ubuntu26.04_amd64.tangkit"]:
                file = base / f"tang-video_{VERSION}_{suffix}"
                file.write_bytes(suffix.encode())
                lines.append(f"{digest(file)}  {file.name}\n")
            valid = "".join(lines)
            manifest.write_text(valid)
            self.assertEqual(len(application_checksums(base)), 2)
            for sample in ["", *lines, valid + lines[0], valid + "unknown  other\n",
                           valid.replace("amd64.deb", "amd64.rpm"), "bad  line  format\n"]:
                manifest.write_text(sample)
                with self.subTest(sample=sample), self.assertRaises((AssertionError, ValueError)):
                    application_checksums(base)
            manifest.write_text(valid)
            source = file.rename(base / "other")
            file.symlink_to(source)
            with self.assertRaises(AssertionError):
                application_checksums(base)
            file.unlink()
            file.write_bytes(b"different")
            with self.assertRaises(AssertionError):
                application_checksums(base)


if __name__ == "__main__":
    unittest.main()
