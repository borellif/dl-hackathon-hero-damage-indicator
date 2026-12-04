"""Unit tests for tools/build_vpk.py (WSL compiler invocation, validation, mirroring, packing)."""

from __future__ import annotations

from pathlib import Path
import subprocess
import tempfile
import unittest

from tools import build_vpk, pack_vpk


class TestBuildVpk(unittest.TestCase):
    """Verify build_vpk orchestration without requiring a local Deadlock/CSDK installation."""

    def test_windows_path_translation_and_non_unc_checks(self) -> None:
        wsl_path = build_vpk.normalize_host_path(
            r"C:\Reduced_CSDK_13\game\bin\win64\resourcecompiler.exe",
            linux_mount_style=True,
        )
        self.assertEqual(
            wsl_path,
            Path("/mnt/c/Reduced_CSDK_13/game/bin/win64/resourcecompiler.exe"),
        )
        self.assertTrue(build_vpk.is_non_unc_windows_path(wsl_path))
        self.assertEqual(
            build_vpk.to_windows_path(wsl_path),
            r"C:\Reduced_CSDK_13\game\bin\win64\resourcecompiler.exe",
        )
        self.assertEqual(build_vpk.derive_sdk_root(wsl_path), Path("/mnt/c/Reduced_CSDK_13"))

        # WSL Linux home/tmp paths and UNC shares are rejected as non-Windows/UNC.
        self.assertFalse(build_vpk.is_non_unc_windows_path(Path("/home/user/project")))
        self.assertFalse(build_vpk.is_non_unc_windows_path(r"\\wsl.localhost\Ubuntu\tmp"))
        with self.assertRaises(build_vpk.BuildVpkError):
            build_vpk.to_windows_path(Path("/home/user/project"))

    def test_compile_validates_invokes_devnull_and_packs_vpk(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            source_dir = tmp_path / "mod" / "panorama"
            compiled_root = tmp_path / "mod" / "compiled"
            output_vpk = tmp_path / "dist" / "hero_damage_indicator.vpk"

            # Create 4 expected Panorama source files.
            sources = {
                "layout/hud_spectate_bar.xml": b"<root />",
                "layout/custom/hdi_highlight.xml": b"<root />",
                "styles/custom/hdi_highlight.css": b".HdiActive {}",
                "scripts/custom/hdi_bridge.js": b"$.Msg('ok');",
            }
            for rel, data in sources.items():
                p = source_dir / rel
                p.parent.mkdir(parents=True, exist_ok=True)
                p.write_bytes(data)

            # Simulate a CSDK tree inside tempdir while mocking non-UNC checks cleanly.
            sdk_root = tmp_path / "fake_sdk"
            compiler_exe = sdk_root / "game" / "bin" / "win64" / "resourcecompiler.exe"
            compiler_exe.parent.mkdir(parents=True, exist_ok=True)
            compiler_exe.write_bytes(b"MZ")

            recorded_calls: list[dict[str, object]] = []

            def fake_runner(cmd, **kwargs):
                recorded_calls.append({"cmd": cmd, "kwargs": kwargs})
                # Emit compiled artifacts matching Source 2 output mapping.
                out_panorama = sdk_root / "game" / "citadel" / "panorama"
                for rel in sources:
                    compiled_rel = build_vpk.expected_compiled_relative_path(Path(rel))
                    target = out_panorama / compiled_rel
                    target.parent.mkdir(parents=True, exist_ok=True)
                    target.write_bytes(b"COMPILED:" + compiled_rel.as_posix().encode("utf-8"))
                return subprocess.CompletedProcess(
                    cmd, 0, stdout="4 compiled, 0 failed\n", stderr=""
                )

            # Patch path checks only for this temp directory since tempdir lives under /tmp.
            orig_is_non_unc = build_vpk.is_non_unc_windows_path
            orig_to_win = build_vpk.to_windows_path
            build_vpk.is_non_unc_windows_path = lambda _p: True  # type: ignore[assignment]
            build_vpk.to_windows_path = lambda p: "C:\\FakeSdk\\" + Path(p).name  # type: ignore[assignment]
            try:
                entries = build_vpk.build_vpk(
                    source_dir=source_dir,
                    compiled_root=compiled_root,
                    output_vpk=output_vpk,
                    compiler_path=compiler_exe,
                    sdk_root=sdk_root,
                    runner=fake_runner,
                )
            finally:
                build_vpk.is_non_unc_windows_path = orig_is_non_unc  # type: ignore[assignment]
                build_vpk.to_windows_path = orig_to_win  # type: ignore[assignment]

            self.assertEqual(len(recorded_calls), 1)
            cmd = recorded_calls[0]["cmd"]
            kwargs = recorded_calls[0]["kwargs"]
            assert isinstance(cmd, list)
            assert isinstance(kwargs, dict)
            self.assertEqual(cmd[0], str(compiler_exe))
            self.assertIn("-f", cmd)
            self.assertIn("-r", cmd)
            self.assertEqual(kwargs["cwd"], str(compiler_exe.parent))
            self.assertEqual(kwargs["stdin"], subprocess.DEVNULL)

            expected_vpk_paths = [
                "panorama/layout/custom/hdi_highlight.vxml_c",
                "panorama/layout/hud_spectate_bar.vxml_c",
                "panorama/scripts/custom/hdi_bridge.vjs_c",
                "panorama/styles/custom/hdi_highlight.vcss_c",
            ]
            self.assertEqual(len(entries), 4)
            self.assertEqual(pack_vpk.list_vpk(output_vpk, verify_crc=True), expected_vpk_paths)

            # Confirm mirrored outputs exist under mod/compiled/panorama/.
            for rel_vpk in expected_vpk_paths:
                self.assertTrue((compiled_root / rel_vpk).is_file())

    def test_compile_fails_on_nonzero_exit_or_missing_output(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            source_dir = tmp_path / "mod" / "panorama"
            compiled_root = tmp_path / "mod" / "compiled"
            sdk_root = tmp_path / "fake_sdk"
            compiler_exe = sdk_root / "game" / "bin" / "win64" / "resourcecompiler.exe"
            compiler_exe.parent.mkdir(parents=True, exist_ok=True)
            compiler_exe.write_bytes(b"MZ")

            src_file = source_dir / "layout" / "hud_spectate_bar.xml"
            src_file.parent.mkdir(parents=True, exist_ok=True)
            src_file.write_bytes(b"<root />")

            orig_is_non_unc = build_vpk.is_non_unc_windows_path
            orig_to_win = build_vpk.to_windows_path
            build_vpk.is_non_unc_windows_path = lambda _p: True  # type: ignore[assignment]
            build_vpk.to_windows_path = lambda p: "C:\\FakeSdk\\" + Path(p).name  # type: ignore[assignment]
            try:
                # Non-zero exit fails immediately with compiler diagnostics.
                def failing_runner(cmd, **_kwargs):
                    return subprocess.CompletedProcess(
                        cmd, 1, stdout="", stderr="ERROR: syntax error in xml"
                    )

                with self.assertRaises(build_vpk.BuildVpkError) as ctx:
                    build_vpk.compile_panorama_sources(
                        source_dir,
                        compiled_root,
                        compiler_exe,
                        sdk_root=sdk_root,
                        runner=failing_runner,
                    )
                self.assertIn("exit code 1", str(ctx.exception))
                self.assertIn("syntax error", str(ctx.exception))

                # Exit 0 without producing expected .vxml_c fails validation.
                def silent_noop_runner(cmd, **_kwargs):
                    return subprocess.CompletedProcess(cmd, 0, stdout="0 compiled", stderr="")

                with self.assertRaises(build_vpk.BuildVpkError) as ctx2:
                    build_vpk.compile_panorama_sources(
                        source_dir,
                        compiled_root,
                        compiler_exe,
                        sdk_root=sdk_root,
                        runner=silent_noop_runner,
                    )
                self.assertIn("missing or empty", str(ctx2.exception))
            finally:
                build_vpk.is_non_unc_windows_path = orig_is_non_unc  # type: ignore[assignment]
                build_vpk.to_windows_path = orig_to_win  # type: ignore[assignment]

    def test_pack_only_skips_compiler(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            compiled_root = tmp_path / "mod" / "compiled"
            compiled_file = compiled_root / "panorama" / "scripts" / "custom" / "hdi_bridge.vjs_c"
            compiled_file.parent.mkdir(parents=True, exist_ok=True)
            compiled_file.write_bytes(b"COMPILED_JS_BYTES")

            output_vpk = tmp_path / "dist" / "hero_damage_indicator.vpk"
            entries = build_vpk.build_vpk(
                source_dir=tmp_path / "nonexistent_source",
                compiled_root=compiled_root,
                output_vpk=output_vpk,
                compiler_path=tmp_path / "nonexistent_compiler.exe",
                pack_only=True,
            )
            self.assertEqual(len(entries), 1)
            self.assertEqual(
                pack_vpk.list_vpk(output_vpk, verify_crc=True),
                ["panorama/scripts/custom/hdi_bridge.vjs_c"],
            )


if __name__ == "__main__":
    unittest.main()
