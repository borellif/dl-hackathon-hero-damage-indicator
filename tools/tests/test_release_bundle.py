"""Unit tests for tools/verify_release_bundle.py and .github/workflows/release.yml."""

from __future__ import annotations

import contextlib
import hashlib
import io
from pathlib import Path
import tempfile
import unittest

from tools import pack_vpk
from tools import verify_release_bundle as vrb

REPO_ROOT = Path(__file__).resolve().parents[2]
COMPILED_MOD_DIR = REPO_ROOT / "mod" / "compiled"
RELEASE_WORKFLOW_PATH = REPO_ROOT / ".github" / "workflows" / "release.yml"


def _create_valid_dist(dist_dir: Path) -> None:
    """Populate ``dist_dir`` with a dummy helper exe, real packed VPK, and SHA256SUMS.txt."""
    (dist_dir / vrb.HELPER_ASSET_NAME).write_bytes(b"MZ-dummy-hdi-helper-binary-content")
    pack_vpk.pack_directory(COMPILED_MOD_DIR, dist_dir / vrb.VPK_ASSET_NAME)
    vrb.generate_checksums(dist_dir)


class ReleaseBundleChecksumTests(unittest.TestCase):
    def test_generate_and_verify_dist_roundtrip(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            _create_valid_dist(dist)

            sums_text = (dist / vrb.CHECKSUMS_ASSET_NAME).read_text(encoding="utf-8")
            lines = sums_text.splitlines()
            self.assertEqual(len(lines), 2)
            for line, expected_name in zip(lines, vrb.RELEASE_BINARY_ASSETS):
                digest, filename = line.split("  ")
                self.assertEqual(filename, expected_name)
                self.assertEqual(len(digest), 64)
                self.assertEqual(digest, digest.lower())
                expected_hex = hashlib.sha256((dist / expected_name).read_bytes()).hexdigest()
                self.assertEqual(digest, expected_hex)

            verified = vrb.verify_dist_bundle(dist)
            self.assertEqual(set(verified.keys()), set(vrb.RELEASE_BINARY_ASSETS))

    def test_tampered_exe_fails_verification(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            _create_valid_dist(dist)

            exe_path = dist / vrb.HELPER_ASSET_NAME
            raw = bytearray(exe_path.read_bytes())
            raw[0] ^= 0x01
            exe_path.write_bytes(bytes(raw))

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "checksum mismatch"):
                vrb.verify_dist_bundle(dist)

    def test_tampered_vpk_fails_verification(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            _create_valid_dist(dist)

            vpk_path = dist / vrb.VPK_ASSET_NAME
            raw = bytearray(vpk_path.read_bytes())
            raw[-1] ^= 0xFF
            vpk_path.write_bytes(bytes(raw))

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "checksum mismatch"):
                vrb.verify_dist_bundle(dist)

    def test_missing_asset_fails_generation_and_verification(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            (dist / vrb.HELPER_ASSET_NAME).write_bytes(b"MZ-only-exe")

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "Missing release asset"):
                vrb.generate_checksums(dist)

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "Missing required release asset"):
                vrb.verify_dist_bundle(dist)

    def test_malformed_checksums_file_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            _create_valid_dist(dist)

            sums_path = dist / vrb.CHECKSUMS_ASSET_NAME
            sums_path.write_text("UPPERCASE_BAD  hdi-helper-windows-x64.exe\n", encoding="utf-8")

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "Malformed SHA256SUMS.txt"):
                vrb.verify_dist_bundle(dist)

    def test_missing_entry_in_checksums_file_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            _create_valid_dist(dist)

            exe_hash = vrb.compute_sha256(dist / vrb.HELPER_ASSET_NAME)
            (dist / vrb.CHECKSUMS_ASSET_NAME).write_text(
                f"{exe_hash}  {vrb.HELPER_ASSET_NAME}\n",
                encoding="utf-8",
            )

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "asset mismatch"):
                vrb.verify_dist_bundle(dist)

    def test_empty_asset_duplicate_and_non_utf8_checksums_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            (dist / vrb.HELPER_ASSET_NAME).write_bytes(b"")
            pack_vpk.pack_directory(COMPILED_MOD_DIR, dist / vrb.VPK_ASSET_NAME)
            with self.assertRaisesRegex(vrb.ReleaseBundleError, "asset is empty"):
                vrb.generate_checksums(dist)

            (dist / vrb.HELPER_ASSET_NAME).write_bytes(b"MZ-valid")
            vrb.generate_checksums(dist)
            exe_hash = vrb.compute_sha256(dist / vrb.HELPER_ASSET_NAME)
            (dist / vrb.CHECKSUMS_ASSET_NAME).write_text(
                f"{exe_hash}  {vrb.HELPER_ASSET_NAME}\n{exe_hash}  {vrb.HELPER_ASSET_NAME}\n",
                encoding="utf-8",
            )
            with self.assertRaisesRegex(vrb.ReleaseBundleError, "Duplicate filename"):
                vrb.verify_dist_bundle(dist)

            (dist / vrb.CHECKSUMS_ASSET_NAME).write_bytes(b"\xff\xfe\x00invalid-utf8")
            with self.assertRaisesRegex(vrb.ReleaseBundleError, "Failed to read checksums"):
                vrb.verify_dist_bundle(dist)


class ReleaseBundleVpkTests(unittest.TestCase):
    def test_valid_compiled_vpk_passes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            vpk_path = Path(tmp) / vrb.VPK_ASSET_NAME
            pack_vpk.pack_directory(COMPILED_MOD_DIR, vpk_path)

            entries = vrb.verify_vpk_bundle(vpk_path)
            self.assertEqual(frozenset(entries), vrb.EXPECTED_VPK_ENTRIES)

    def test_forbidden_top_bar_override_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "src"
            for rel in vrb.EXPECTED_VPK_ENTRIES:
                target = root / rel
                target.parent.mkdir(parents=True, exist_ok=True)
                target.write_bytes(b"compiled")
            forbidden = root / "panorama/layout/citadel_hud_top_bar.vxml_c"
            forbidden.write_bytes(b"active-play-override")

            vpk_path = Path(tmp) / vrb.VPK_ASSET_NAME
            pack_vpk.pack_directory(root, vpk_path)

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "Forbidden active-play override"):
                vrb.verify_vpk_bundle(vpk_path)

    def test_missing_expected_vpk_entry_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp) / "src"
            only_one = root / "panorama/layout/hud_spectate_bar.vxml_c"
            only_one.parent.mkdir(parents=True, exist_ok=True)
            only_one.write_bytes(b"compiled")

            vpk_path = Path(tmp) / vrb.VPK_ASSET_NAME
            pack_vpk.pack_directory(root, vpk_path)

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "Unexpected VPK contents"):
                vrb.verify_vpk_bundle(vpk_path)

    def test_corrupt_vpk_crc_rejected(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            vpk_path = Path(tmp) / vrb.VPK_ASSET_NAME
            pack_vpk.pack_directory(COMPILED_MOD_DIR, vpk_path)

            raw = bytearray(vpk_path.read_bytes())
            raw[-1] ^= 0x55
            vpk_path.write_bytes(bytes(raw))

            with self.assertRaisesRegex(vrb.ReleaseBundleError, "CRC32 mismatch"):
                vrb.verify_vpk_bundle(vpk_path)


class ReleaseWorkflowValidationTests(unittest.TestCase):
    def test_repo_release_workflow_passes(self) -> None:
        vrb.verify_release_workflow(RELEASE_WORKFLOW_PATH)

    def test_workflow_missing_tag_trigger_rejected(self) -> None:
        text = RELEASE_WORKFLOW_PATH.read_text(encoding="utf-8").replace('- "v*"', '- "release-*"')
        with tempfile.TemporaryDirectory() as tmp:
            wf = Path(tmp) / "release.yml"
            wf.write_text(text, encoding="utf-8")
            with self.assertRaisesRegex(vrb.ReleaseBundleError, "tags 'v\\*'"):
                vrb.verify_release_workflow(wf)

    def test_workflow_wrong_runner_rejected(self) -> None:
        text = RELEASE_WORKFLOW_PATH.read_text(encoding="utf-8").replace(
            "runs-on: windows-latest", "runs-on: ubuntu-latest"
        )
        with tempfile.TemporaryDirectory() as tmp:
            wf = Path(tmp) / "release.yml"
            wf.write_text(text, encoding="utf-8")
            with self.assertRaisesRegex(vrb.ReleaseBundleError, "windows-latest"):
                vrb.verify_release_workflow(wf)

    def test_workflow_missing_asset_rejected(self) -> None:
        text = RELEASE_WORKFLOW_PATH.read_text(encoding="utf-8").replace(
            vrb.CHECKSUMS_ASSET_NAME, "CHECKSUMS.txt"
        )
        with tempfile.TemporaryDirectory() as tmp:
            wf = Path(tmp) / "release.yml"
            wf.write_text(text, encoding="utf-8")
            with self.assertRaisesRegex(vrb.ReleaseBundleError, "missing required asset"):
                vrb.verify_release_workflow(wf)

    def test_workflow_hardening_negative_cases(self) -> None:
        base = RELEASE_WORKFLOW_PATH.read_text(encoding="utf-8")
        cases = (
            (base.replace("contents: write", "write-all").replace("permissions:\n  write-all", "permissions: write-all"), "write-all"),
            (base + "\n# ghp_0123456789abcdefghijklmnopqrstuvwxyz\n", "Hardcoded token"),
            (base + "\n# https://example.com/leak\n", "Unexpected network URL"),
            (base.replace("  push:", "\tpush:"), "tab indentation"),
            (base.replace("$PSNativeCommandUseErrorActionPreference = $true", "# disabled"), "PSNativeCommandUseErrorActionPreference"),
            (base.replace("github.event_name == 'push' && ", ""), "push events"),
        )
        with tempfile.TemporaryDirectory() as tmp:
            for idx, (mutated, pattern) in enumerate(cases):
                wf = Path(tmp) / f"release_{idx}.yml"
                wf.write_text(mutated, encoding="utf-8")
                with self.assertRaisesRegex(vrb.ReleaseBundleError, pattern):
                    vrb.verify_release_workflow(wf)

    def test_cli_exit_codes(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            dist = Path(tmp)
            (dist / vrb.HELPER_ASSET_NAME).write_bytes(b"MZ-cli-test")
            pack_vpk.pack_directory(COMPILED_MOD_DIR, dist / vrb.VPK_ASSET_NAME)

            stdout = io.StringIO()
            stderr = io.StringIO()
            with contextlib.redirect_stdout(stdout), contextlib.redirect_stderr(stderr):
                self.assertEqual(vrb.main([]), 2)
                self.assertEqual(vrb.main(["--generate-sums", str(dist)]), 0)
                self.assertEqual(vrb.main(["--verify-vpk", str(dist / vrb.VPK_ASSET_NAME)]), 0)
                self.assertEqual(vrb.main(["--verify-dist", str(dist)]), 0)
                self.assertEqual(vrb.main(["--check-workflow", str(RELEASE_WORKFLOW_PATH)]), 0)

                # Mutate 1 byte -> non-zero exit code.
                exe = dist / vrb.HELPER_ASSET_NAME
                exe.write_bytes(b"MZ-cli-tampered")
                self.assertEqual(vrb.main(["--verify-dist", str(dist)]), 1)


if __name__ == "__main__":
    unittest.main()
