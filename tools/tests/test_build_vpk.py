"""Unit tests for tools/build_vpk.py (WSL compiler invocation, validation, mirroring, packing)."""

from __future__ import annotations

import contextlib
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest import mock

from tools import build_vpk, pack_vpk


@contextlib.contextmanager
def _patch_temp_sdk_windows_paths(sdk_root: Path):
    """Map ``sdk_root`` inside ``/tmp`` to a virtual ``/mnt/c/FakeSdk`` via ``mock.patch``.

    Delegates every other path to the real ``is_non_unc_windows_path`` and
    ``to_windows_path`` implementations so path translation logic remains exercised.
    """
    real_is_non_unc = build_vpk.is_non_unc_windows_path
    real_to_win = build_vpk.to_windows_path
    virtual_root = Path("/mnt/c/FakeSdk")

    def _mapped_path(path: Path | str) -> Path | str:
        try:
            rel = Path(path).relative_to(sdk_root)
        except ValueError:
            return path
        return virtual_root / rel

    def _is_non_unc(path: Path | str) -> bool:
        return real_is_non_unc(_mapped_path(path))

    def _to_win(path: Path | str) -> str:
        return real_to_win(_mapped_path(path))

    with (
        mock.patch.object(build_vpk, "is_non_unc_windows_path", side_effect=_is_non_unc),
        mock.patch.object(build_vpk, "to_windows_path", side_effect=_to_win),
    ):
        yield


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

    def test_compile_enforces_non_unc_paths_and_formats_windows_input_glob(self) -> None:
        """Verify real ``is_non_unc_windows_path`` and ``to_windows_path`` without bypassing them."""
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            source_dir = tmp_path / "mod" / "panorama"
            compiled_root = tmp_path / "mod" / "compiled"
            src_file = source_dir / "layout" / "hud_spectate_bar.xml"
            src_file.parent.mkdir(parents=True, exist_ok=True)
            src_file.write_bytes(b"<root />")

            # 1. A real Linux /tmp compiler path is rejected without patching path checks.
            linux_sdk = tmp_path / "linux_sdk"
            linux_compiler = linux_sdk / "game" / "bin" / "win64" / "resourcecompiler.exe"
            linux_compiler.parent.mkdir(parents=True, exist_ok=True)
            linux_compiler.write_bytes(b"MZ")
            if not build_vpk.is_non_unc_windows_path(linux_compiler.parent):
                with self.assertRaises(build_vpk.BuildVpkError) as rejected_ctx:
                    build_vpk.compile_panorama_sources(
                        build_vpk.CompileConfig(
                            source_dir=source_dir,
                            compiled_root=compiled_root,
                            compiler_path=linux_compiler,
                        )
                    )
                self.assertIn("non-UNC Windows path", str(rejected_ctx.exception))

            # 2. A real /mnt/c/... compiler path passes unpatched validation and formats -i C:\...\*.
            wsl_compiler = Path("/mnt/c/Reduced_CSDK_13/game/bin/win64/resourcecompiler.exe")
            real_exists = Path.exists

            def _fake_exists(path_self: Path) -> bool:
                if path_self == wsl_compiler:
                    return True
                return real_exists(path_self)

            # 2a. Valid /mnt/c compiler paired with non-Windows sdk_root is rejected.
            if not build_vpk.is_non_unc_windows_path(linux_sdk):
                with mock.patch.object(Path, "exists", autospec=True, side_effect=_fake_exists):
                    with self.assertRaises(build_vpk.BuildVpkError) as stage_ctx:
                        build_vpk.compile_panorama_sources(
                            build_vpk.CompileConfig(
                                source_dir=source_dir,
                                compiled_root=compiled_root,
                                compiler_path=wsl_compiler,
                                sdk_root=linux_sdk,
                            )
                        )
                self.assertIn("SDK staging directory must be a non-UNC Windows path", str(stage_ctx.exception))

            # 2b. Valid /mnt/c compiler derives /mnt/c/Reduced_CSDK_13 and builds exact -i glob.
            recorded: list[tuple[list[str], dict[str, object]]] = []

            def capture_runner(cmd, **kwargs):
                recorded.append((list(cmd), dict(kwargs)))
                return subprocess.CompletedProcess(cmd, 1, stdout="", stderr="captured dry-run")

            with (
                mock.patch.object(Path, "exists", autospec=True, side_effect=_fake_exists),
                mock.patch.object(
                    build_vpk,
                    "_stage_panorama_sources",
                    return_value=[Path("layout/hud_spectate_bar.vxml_c")],
                ),
            ):
                with self.assertRaises(build_vpk.BuildVpkError):
                    build_vpk.compile_panorama_sources(
                        build_vpk.CompileConfig(
                            source_dir=source_dir,
                            compiled_root=compiled_root,
                            compiler_path=wsl_compiler,
                        ),
                        runner=capture_runner,
                    )

            self.assertEqual(len(recorded), 1)
            cmd, kwargs = recorded[0]
            self.assertEqual(
                cmd,
                [
                    "/mnt/c/Reduced_CSDK_13/game/bin/win64/resourcecompiler.exe",
                    "-f",
                    "-r",
                    "-i",
                    r"C:\Reduced_CSDK_13\content\citadel\panorama\*",
                ],
            )
            self.assertEqual(kwargs["cwd"], "/mnt/c/Reduced_CSDK_13/game/bin/win64")
            self.assertEqual(kwargs["stdin"], subprocess.DEVNULL)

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

            config = build_vpk.CompileConfig(
                source_dir=source_dir,
                compiled_root=compiled_root,
                compiler_path=compiler_exe,
                sdk_root=sdk_root,
            )
            with _patch_temp_sdk_windows_paths(sdk_root):
                entries = build_vpk.build_vpk(config, output_vpk, runner=fake_runner)

            self.assertEqual(len(recorded_calls), 1)
            cmd = recorded_calls[0]["cmd"]
            kwargs = recorded_calls[0]["kwargs"]
            assert isinstance(cmd, list)
            assert isinstance(kwargs, dict)
            self.assertEqual(
                cmd,
                [
                    str(compiler_exe),
                    "-f",
                    "-r",
                    "-i",
                    r"C:\FakeSdk\content\citadel\panorama\*",
                ],
            )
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

    def test_compile_cleans_stale_staged_files_before_compile(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            source_dir = tmp_path / "mod" / "panorama"
            compiled_root = tmp_path / "mod" / "compiled"
            sdk_root = tmp_path / "fake_sdk"
            compiler_exe = sdk_root / "game" / "bin" / "win64" / "resourcecompiler.exe"
            compiler_exe.parent.mkdir(parents=True, exist_ok=True)
            compiler_exe.write_bytes(b"MZ")

            fresh_src = source_dir / "layout" / "hud_spectate_bar.xml"
            fresh_src.parent.mkdir(parents=True, exist_ok=True)
            fresh_src.write_bytes(b"<root fresh='1' />")

            # Seed stale staged files left over from a prior compile run.
            staged_panorama = sdk_root / "content" / "citadel" / "panorama"
            stale_files = [
                staged_panorama / "layout" / "deleted_old_layout.xml",
                staged_panorama / "styles" / "custom" / "removed.css",
                staged_panorama / "scripts" / "custom" / "removed.js",
            ]
            for stale in stale_files:
                stale.parent.mkdir(parents=True, exist_ok=True)
                stale.write_bytes(b"STALE")

            observed_staged_files: list[str] = []

            def fake_runner(cmd, **_kwargs):
                observed_staged_files.extend(
                    sorted(
                        p.relative_to(staged_panorama).as_posix()
                        for p in staged_panorama.rglob("*")
                        if p.is_file()
                    )
                )
                out = sdk_root / "game" / "citadel" / "panorama" / "layout" / "hud_spectate_bar.vxml_c"
                out.parent.mkdir(parents=True, exist_ok=True)
                out.write_bytes(b"FRESH_VXML_C")
                return subprocess.CompletedProcess(cmd, 0, stdout="1 compiled", stderr="")

            config = build_vpk.CompileConfig(
                source_dir=source_dir,
                compiled_root=compiled_root,
                compiler_path=compiler_exe,
                sdk_root=sdk_root,
            )
            with _patch_temp_sdk_windows_paths(sdk_root):
                build_vpk.compile_panorama_sources(config, runner=fake_runner)

            # Only the current fresh source file was staged when resourcecompiler.exe ran.
            self.assertEqual(observed_staged_files, ["layout/hud_spectate_bar.xml"])
            for stale in stale_files:
                self.assertFalse(stale.exists())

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

            config = build_vpk.CompileConfig(
                source_dir=source_dir,
                compiled_root=compiled_root,
                compiler_path=compiler_exe,
                sdk_root=sdk_root,
            )
            with _patch_temp_sdk_windows_paths(sdk_root):
                # Non-zero exit fails immediately with compiler diagnostics.
                def failing_runner(cmd, **_kwargs):
                    return subprocess.CompletedProcess(
                        cmd, 1, stdout="", stderr="ERROR: syntax error in xml"
                    )

                with self.assertRaises(build_vpk.BuildVpkError) as ctx:
                    build_vpk.compile_panorama_sources(config, runner=failing_runner)
                self.assertIn("exit code 1", str(ctx.exception))
                self.assertIn("syntax error", str(ctx.exception))

                # Exit 0 without producing expected .vxml_c fails validation.
                def silent_noop_runner(cmd, **_kwargs):
                    return subprocess.CompletedProcess(cmd, 0, stdout="0 compiled", stderr="")

                with self.assertRaises(build_vpk.BuildVpkError) as ctx2:
                    build_vpk.compile_panorama_sources(config, runner=silent_noop_runner)
                self.assertIn("missing or empty", str(ctx2.exception))

    def test_pack_only_skips_compiler(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            compiled_root = tmp_path / "mod" / "compiled"
            compiled_file = compiled_root / "panorama" / "scripts" / "custom" / "hdi_bridge.vjs_c"
            compiled_file.parent.mkdir(parents=True, exist_ok=True)
            compiled_file.write_bytes(b"COMPILED_JS_BYTES")

            output_vpk = tmp_path / "dist" / "hero_damage_indicator.vpk"
            config = build_vpk.CompileConfig(
                source_dir=tmp_path / "nonexistent_source",
                compiled_root=compiled_root,
                compiler_path=tmp_path / "nonexistent_compiler.exe",
            )
            entries = build_vpk.build_vpk(config, output_vpk, pack_only=True)
            self.assertEqual(len(entries), 1)
            self.assertEqual(
                pack_vpk.list_vpk(output_vpk, verify_crc=True),
                ["panorama/scripts/custom/hdi_bridge.vjs_c"],
            )


if __name__ == "__main__":
    unittest.main()
