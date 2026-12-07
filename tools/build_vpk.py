#!/usr/bin/env python3
"""Compile Deadlock Panorama mod sources and package them into a VPK v2 archive.

Orchestrates:
1. Staging ``mod/panorama/`` sources (``.xml``, ``.css``, ``.js``) into the
   Reduced CSDK content tree.
2. Invoking ``resourcecompiler.exe -f -r`` safely from WSL (non-UNC Windows
   working directory + ``stdin=subprocess.DEVNULL``) or native Windows.
3. Validating every expected compiled ``.vxml_c`` / ``.vcss_c`` / ``.vjs_c``
   artifact and mirroring them into ``mod/compiled/panorama/``.
4. Packing ``mod/compiled/`` into ``dist/hero_damage_indicator.vpk`` via
   ``tools/pack_vpk.py`` and verifying CRC32 integrity.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

try:
    from tools import pack_vpk
except ImportError:  # pragma: no cover - direct script execution fallback
    import pack_vpk  # type: ignore[no-redef]

DEFAULT_WIN_COMPILER = r"C:\Reduced_CSDK_13\game\bin\win64\resourcecompiler.exe"
DEFAULT_GAME_DIR = "citadel"
DEFAULT_OUTPUT_REL = Path("dist") / "hero_damage_indicator.vpk"
DEFAULT_SOURCE_REL = Path("mod") / "panorama"
DEFAULT_COMPILED_REL = Path("mod") / "compiled"

COMPILED_EXTENSION_MAP: dict[str, str] = {
    ".xml": ".vxml_c",
    ".css": ".vcss_c",
    ".js": ".vjs_c",
}

_WIN_DRIVE_RE = re.compile(r"^([A-Za-z]):[\\/](.*)$")
_WSL_MOUNT_RE = re.compile(r"^[/\\]mnt[/\\]([A-Za-z])(?:[/\\](.*))?$")


class BuildVpkError(RuntimeError):
    """Raised when Panorama compilation, output validation, or packing fails."""


@dataclass(frozen=True)
class CompileConfig:
    """Paths and options for staging and compiling Panorama sources."""

    source_dir: Path
    compiled_root: Path
    compiler_path: Path
    sdk_root: Path | None = None
    game_dir: str = DEFAULT_GAME_DIR

    @property
    def resolved_sdk_root(self) -> Path:
        """Return explicit ``sdk_root`` or derive it from ``compiler_path``."""
        return self.sdk_root if self.sdk_root is not None else derive_sdk_root(self.compiler_path)


def repo_root() -> Path:
    """Return the repository root directory (parent of ``tools/``)."""
    return Path(__file__).resolve().parent.parent


def normalize_host_path(raw_path: str | Path, *, linux_mount_style: bool | None = None) -> Path:
    """Convert a Windows drive path to ``/mnt/<drive>/...`` on Linux/WSL if needed."""
    text = str(raw_path).strip()
    use_wsl_mounts = (sys.platform != "win32") if linux_mount_style is None else linux_mount_style
    if use_wsl_mounts:
        match = _WIN_DRIVE_RE.match(text)
        if match:
            drive = match.group(1).lower()
            rest = match.group(2).replace("\\", "/")
            return Path(f"/mnt/{drive}/{rest}")
    return Path(text)


def to_windows_path(path: Path | str) -> str:
    """Convert a WSL ``/mnt/<drive>/...`` or native Windows path to ``X:\\...`` format."""
    text = str(path)
    if _WIN_DRIVE_RE.match(text):
        return text.replace("/", "\\")
    match = _WSL_MOUNT_RE.match(text)
    if match:
        drive = match.group(1).upper()
        rest = (match.group(2) or "").replace("/", "\\")
        return f"{drive}:\\{rest}" if rest else f"{drive}:\\"
    raise BuildVpkError(
        f"Path {text!r} is not on a Windows drive (would become a UNC path in WSL). "
        "Place the compiler and staging directories under a Windows drive such as /mnt/c/."
    )


def is_non_unc_windows_path(path: Path | str) -> bool:
    """Return True if ``path`` refers to a local Windows drive rather than a UNC share."""
    text = str(path)
    if text.startswith("\\\\") or text.startswith("//"):
        return False
    return bool(_WIN_DRIVE_RE.match(text) or _WSL_MOUNT_RE.match(text))


def derive_sdk_root(compiler_path: Path) -> Path:
    """Derive ``<sdk_root>`` from ``<sdk_root>/game/bin/win64/resourcecompiler.exe``."""
    if len(compiler_path.parents) < 4:
        raise BuildVpkError(
            f"Cannot derive SDK root from compiler path {compiler_path}; "
            "pass --sdk-root explicitly."
        )
    return compiler_path.parents[3]


def discover_source_files(source_dir: Path) -> list[Path]:
    """Return sorted relative paths of all Panorama source files under ``source_dir``."""
    if not source_dir.exists() or not source_dir.is_dir():
        raise BuildVpkError(f"Panorama source directory does not exist: {source_dir}")

    rel_paths: list[Path] = []
    for file_path in sorted(source_dir.rglob("*")):
        if not file_path.is_file():
            continue
        rel = file_path.relative_to(source_dir)
        ext = file_path.suffix.lower()
        if ext not in COMPILED_EXTENSION_MAP:
            raise BuildVpkError(
                f"Unsupported source file {rel.as_posix()!r} in {source_dir}; "
                f"supported extensions: {', '.join(sorted(COMPILED_EXTENSION_MAP))}"
            )
        rel_paths.append(rel)

    if not rel_paths:
        raise BuildVpkError(f"No Panorama source files found in {source_dir}")
    return rel_paths


def expected_compiled_relative_path(source_rel_path: Path) -> Path:
    """Map a relative Panorama source path (e.g. ``layout/a.xml``) to its compiled path."""
    ext = source_rel_path.suffix.lower()
    if ext not in COMPILED_EXTENSION_MAP:
        raise BuildVpkError(f"Unsupported Panorama extension: {source_rel_path.as_posix()!r}")
    return source_rel_path.with_suffix(COMPILED_EXTENSION_MAP[ext])


def _validate_game_dir(game_dir: str) -> str:
    """Ensure ``game_dir`` is a single safe directory name without path traversal."""
    cleaned = game_dir.strip()
    if (
        not cleaned
        or cleaned in (".", "..")
        or Path(cleaned).name != cleaned
        or "/" in cleaned
        or "\\" in cleaned
    ):
        raise BuildVpkError(f"Invalid SDK game directory name: {game_dir!r}")
    return cleaned


def _format_process_output(result: subprocess.CompletedProcess[str]) -> str:
    """Combine non-empty trimmed stdout and stderr from a subprocess result."""
    return "\n".join(
        part for part in ((result.stdout or "").strip(), (result.stderr or "").strip()) if part
    )


def _stage_panorama_sources(
    source_dir: Path,
    source_rel_paths: list[Path],
    staged_panorama_dir: Path,
    compiled_sdk_panorama_dir: Path,
) -> list[Path]:
    """Clean ``staged_panorama_dir``, copy fresh sources, and purge stale compiled outputs."""
    if staged_panorama_dir.exists():
        shutil.rmtree(staged_panorama_dir)
    staged_panorama_dir.mkdir(parents=True, exist_ok=True)

    expected_rel_outputs: list[Path] = []
    for rel_src in source_rel_paths:
        staged_src = staged_panorama_dir / rel_src
        staged_src.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(source_dir / rel_src, staged_src)

        rel_compiled = expected_compiled_relative_path(rel_src)
        expected_rel_outputs.append(rel_compiled)

        # Remove any stale compiled artifact so we only accept freshly compiled outputs.
        stale_out = compiled_sdk_panorama_dir / rel_compiled
        if stale_out.exists():
            stale_out.unlink()

    return expected_rel_outputs


def compile_panorama_sources(
    config: CompileConfig,
    *,
    runner=subprocess.run,
) -> list[Path]:
    """Stage ``config.source_dir``, run ``resourcecompiler.exe -f -r``, validate, and mirror outputs.

    Returns the sorted list of mirrored compiled paths relative to ``config.compiled_root``
    (each beginning with ``panorama/``).
    """
    game_dir = _validate_game_dir(config.game_dir)
    source_rel_paths = discover_source_files(config.source_dir)
    if not config.compiler_path.exists():
        raise BuildVpkError(
            f"resourcecompiler.exe not found at {config.compiler_path}. "
            "Install Reduced_CSDK_13 or pass --compiler / HDI_RESOURCE_COMPILER."
        )

    resolved_sdk_root = config.resolved_sdk_root
    compiler_cwd = config.compiler_path.parent
    if not is_non_unc_windows_path(compiler_cwd):
        raise BuildVpkError(
            f"Compiler working directory must be a non-UNC Windows path, got: {compiler_cwd}"
        )

    staged_panorama_dir = resolved_sdk_root / "content" / game_dir / "panorama"
    compiled_sdk_panorama_dir = resolved_sdk_root / "game" / game_dir / "panorama"
    if not is_non_unc_windows_path(staged_panorama_dir):
        raise BuildVpkError(
            f"SDK staging directory must be a non-UNC Windows path, got: {staged_panorama_dir}"
        )

    expected_rel_outputs = _stage_panorama_sources(
        config.source_dir,
        source_rel_paths,
        staged_panorama_dir,
        compiled_sdk_panorama_dir,
    )

    win_input_glob = f"{to_windows_path(staged_panorama_dir)}\\*"
    cmd = [
        str(config.compiler_path),
        "-f",
        "-r",
        "-i",
        win_input_glob,
    ]

    result = runner(
        cmd,
        cwd=str(compiler_cwd),
        stdin=subprocess.DEVNULL,
        stdout=subprocess.PIPE,
        stderr=subprocess.PIPE,
        text=True,
        check=False,
    )

    if result.returncode != 0:
        details = _format_process_output(result)
        raise BuildVpkError(
            f"resourcecompiler.exe failed with exit code {result.returncode}.\n"
            f"Command: {' '.join(cmd)}\n"
            f"CWD: {compiler_cwd}"
            + (f"\n{details}" if details else "")
        )

    # Verify every expected compiled resource was produced and is non-empty.
    missing_or_empty: list[str] = []
    for rel_compiled in expected_rel_outputs:
        sdk_output = compiled_sdk_panorama_dir / rel_compiled
        if not sdk_output.is_file() or sdk_output.stat().st_size == 0:
            missing_or_empty.append(str(sdk_output))

    if missing_or_empty:
        details = _format_process_output(result)
        raise BuildVpkError(
            "resourcecompiler.exe exited 0 but expected compiled outputs are missing or empty:\n"
            + "\n".join(f"  - {item}" for item in missing_or_empty)
            + (f"\nCompiler output:\n{details}" if details else "")
        )

    # Mirror compiled outputs cleanly into mod/compiled/panorama/.
    mirror_panorama_dir = config.compiled_root / "panorama"
    if mirror_panorama_dir.exists():
        shutil.rmtree(mirror_panorama_dir)
    mirror_panorama_dir.mkdir(parents=True, exist_ok=True)

    mirrored_rel_paths: list[Path] = []
    for rel_compiled in sorted(expected_rel_outputs):
        src_compiled = compiled_sdk_panorama_dir / rel_compiled
        dst_compiled = mirror_panorama_dir / rel_compiled
        dst_compiled.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(src_compiled, dst_compiled)
        mirrored_rel_paths.append(Path("panorama") / rel_compiled)

    return mirrored_rel_paths


def build_vpk(
    config: CompileConfig,
    output_vpk: Path,
    *,
    pack_only: bool = False,
    runner=subprocess.run,
) -> list[pack_vpk.VpkEntry]:
    """Run compilation (unless ``pack_only``) and pack ``config.compiled_root`` into ``output_vpk``."""
    if not pack_only:
        compile_panorama_sources(config, runner=runner)

    if not config.compiled_root.exists() or not config.compiled_root.is_dir():
        raise BuildVpkError(f"Compiled directory does not exist: {config.compiled_root}")

    compiled_files = [p for p in config.compiled_root.rglob("*") if p.is_file()]
    if not compiled_files:
        raise BuildVpkError(f"No compiled files found under {config.compiled_root} to pack.")

    entries = pack_vpk.pack_directory(config.compiled_root, output_vpk)
    pack_vpk.verify_vpk(output_vpk)
    return entries


def build_arg_parser() -> argparse.ArgumentParser:
    root = repo_root()
    default_compiler = os.environ.get("HDI_RESOURCE_COMPILER", DEFAULT_WIN_COMPILER)
    default_output = os.environ.get("HDI_VPK_OUTPUT", str(root / DEFAULT_OUTPUT_REL))
    default_game = os.environ.get("HDI_CSDK_GAME", DEFAULT_GAME_DIR)

    parser = argparse.ArgumentParser(
        description=(
            "Compile mod/panorama/ via Reduced_CSDK_13 resourcecompiler.exe, "
            "mirror outputs to mod/compiled/panorama/, and pack hero_damage_indicator.vpk."
        ),
    )
    parser.add_argument(
        "--source-dir",
        type=Path,
        default=root / DEFAULT_SOURCE_REL,
        help="Panorama source directory containing layout/, styles/, scripts/ (default: mod/panorama).",
    )
    parser.add_argument(
        "--compiled-dir",
        type=Path,
        default=root / DEFAULT_COMPILED_REL,
        help="Mirrored compiled content root to pack into the VPK (default: mod/compiled).",
    )
    parser.add_argument(
        "-o",
        "--output",
        type=Path,
        default=Path(default_output),
        help=(
            "Destination VPK path "
            "(default: dist/hero_damage_indicator.vpk or $HDI_VPK_OUTPUT)."
        ),
    )
    parser.add_argument(
        "--compiler",
        type=str,
        default=default_compiler,
        help=(
            "Path to resourcecompiler.exe "
            "(default: C:\\Reduced_CSDK_13\\game\\bin\\win64\\resourcecompiler.exe "
            "or $HDI_RESOURCE_COMPILER)."
        ),
    )
    parser.add_argument(
        "--sdk-root",
        type=str,
        default=None,
        help="Optional override for Reduced_CSDK_13 root directory (derived from --compiler by default).",
    )
    parser.add_argument(
        "--game-dir",
        type=str,
        default=default_game,
        help="SDK content/game subdirectory name (default: citadel or $HDI_CSDK_GAME).",
    )
    parser.add_argument(
        "--pack-only",
        action="store_true",
        help="Skip resourcecompiler.exe and pack existing --compiled-dir directly into --output.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    compiler_path = normalize_host_path(args.compiler)
    sdk_root = normalize_host_path(args.sdk_root) if args.sdk_root else None

    config = CompileConfig(
        source_dir=args.source_dir,
        compiled_root=args.compiled_dir,
        compiler_path=compiler_path,
        sdk_root=sdk_root,
        game_dir=args.game_dir,
    )

    try:
        entries = build_vpk(config, args.output, pack_only=args.pack_only)
        print(f"Built VPK: {args.output} ({len(entries)} entries)")
        for entry in sorted(entries, key=lambda e: e.path):
            print(f"  - {entry.path} ({entry.entry_length} bytes, crc32=0x{entry.crc:08x})")
        return 0
    except (BuildVpkError, OSError, pack_vpk.VpkError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
