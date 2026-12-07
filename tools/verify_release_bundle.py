#!/usr/bin/env python3
"""Generate and verify release bundle artifacts, VPK integrity, and release.yml.

Supports the 3-asset Windows release bundle contract:
  1. ``hdi-helper-windows-x64.exe``
  2. ``hero_damage_indicator.vpk``
  3. ``SHA256SUMS.txt``
"""

from __future__ import annotations

import argparse
from collections.abc import Sequence
import hashlib
from pathlib import Path
import re
import sys

try:
    from tools import pack_vpk
except ImportError:  # pragma: no cover - direct script execution fallback
    import pack_vpk  # type: ignore[no-redef]

HELPER_ASSET_NAME = "hdi-helper-windows-x64.exe"
VPK_ASSET_NAME = "hero_damage_indicator.vpk"
CHECKSUMS_ASSET_NAME = "SHA256SUMS.txt"

RELEASE_BINARY_ASSETS: tuple[str, ...] = (
    HELPER_ASSET_NAME,
    VPK_ASSET_NAME,
)
ALL_RELEASE_ASSETS: tuple[str, ...] = (
    HELPER_ASSET_NAME,
    VPK_ASSET_NAME,
    CHECKSUMS_ASSET_NAME,
)

EXPECTED_VPK_ENTRIES: frozenset[str] = frozenset(
    {
        "panorama/layout/hud_spectate_bar.vxml_c",
        "panorama/layout/custom/hdi_highlight.vxml_c",
        "panorama/layout/custom/hdi_settings.vxml_c",
        "panorama/styles/custom/hdi_highlight.vcss_c",
        "panorama/styles/custom/hdi_settings.vcss_c",
        "panorama/scripts/custom/hdi_bridge.vjs_c",
    }
)

FORBIDDEN_VPK_SUBSTRINGS: tuple[str, ...] = ("citadel_hud_top_bar",)

_SHA256_LINE_RE = re.compile(r"^([0-9a-f]{64})  ([^\s/\\]+)$")
_URL_RE = re.compile(r"https?://[^\s'\"`]+", re.IGNORECASE)
_SECRET_LITERAL_RE = re.compile(r"\b(ghp_[A-Za-z0-9]{20,}|github_pat_[A-Za-z0-9_]{20,})\b")


class ReleaseBundleError(ValueError):
    """Raised when release bundle artifacts, checksums, or workflow config are invalid."""


def compute_sha256(file_path: Path | str) -> str:
    """Return the lowercase 64-character hex SHA-256 digest for ``file_path``."""
    path = Path(file_path)
    if not path.is_file():
        raise ReleaseBundleError(f"Release asset does not exist: {path}")

    digest = hashlib.sha256()
    with path.open("rb") as fp:
        while True:
            chunk = fp.read(65536)
            if not chunk:
                break
            digest.update(chunk)
    return digest.hexdigest()


def generate_checksums(
    dist_dir: Path | str,
    *,
    assets: Sequence[str] = RELEASE_BINARY_ASSETS,
) -> Path:
    """Generate ``SHA256SUMS.txt`` inside ``dist_dir`` for ``assets``."""
    root = Path(dist_dir)
    if not root.is_dir():
        raise ReleaseBundleError(f"Release dist directory does not exist: {root}")

    lines: list[str] = []
    for filename in assets:
        asset_path = root / filename
        if not asset_path.is_file():
            raise ReleaseBundleError(f"Missing release asset: {asset_path}")
        if asset_path.stat().st_size == 0:
            raise ReleaseBundleError(f"Release asset is empty: {asset_path}")
        lines.append(f"{compute_sha256(asset_path)}  {filename}")

    sums_path = root / CHECKSUMS_ASSET_NAME
    sums_path.write_text("\n".join(lines) + "\n", encoding="utf-8", newline="\n")
    return sums_path


def parse_checksums_file(sums_path: Path | str) -> dict[str, str]:
    """Parse a standard ``sha256sum`` file into ``{filename: lowercase_hex}``."""
    path = Path(sums_path)
    if not path.is_file():
        raise ReleaseBundleError(f"Checksums file does not exist: {path}")

    try:
        raw_text = path.read_text(encoding="utf-8")
    except (UnicodeDecodeError, OSError) as exc:
        raise ReleaseBundleError(f"Failed to read checksums file {path}: {exc}") from exc

    parsed: dict[str, str] = {}
    for line_no, line in enumerate(raw_text.splitlines(), start=1):
        if line.strip() == "":
            continue
        match = _SHA256_LINE_RE.match(line)
        if not match:
            raise ReleaseBundleError(
                f"Malformed SHA256SUMS.txt entry on line {line_no}: {line!r} "
                "(expected '<64-lowercase-hex>  <filename>')"
            )
        digest, filename = match.group(1), match.group(2)
        if filename in ("..", ".") or ".." in filename:
            raise ReleaseBundleError(f"Unsafe filename in SHA256SUMS.txt: {filename!r}")
        if filename in parsed:
            raise ReleaseBundleError(f"Duplicate filename in SHA256SUMS.txt: {filename!r}")
        parsed[filename] = digest

    if not parsed:
        raise ReleaseBundleError(f"Checksums file is empty: {path}")

    return parsed


def verify_vpk_bundle(
    vpk_path: Path | str,
    *,
    expected_entries: frozenset[str] = EXPECTED_VPK_ENTRIES,
) -> list[str]:
    """Validate VPK v2 header, CRC32 checksums, exact Panorama payload, and Spectator-only safety."""
    path = Path(vpk_path)
    if not path.is_file():
        raise ReleaseBundleError(f"VPK asset does not exist: {path}")

    try:
        entries = pack_vpk.verify_vpk(path)
    except pack_vpk.VpkError as exc:
        raise ReleaseBundleError(f"VPK verification failed for {path}: {exc}") from exc

    entry_paths = sorted(entry.path for entry in entries)
    for entry_path in entry_paths:
        lowered = entry_path.lower()
        for forbidden in FORBIDDEN_VPK_SUBSTRINGS:
            if forbidden in lowered:
                raise ReleaseBundleError(
                    f"Forbidden active-play override found in VPK: {entry_path!r}"
                )

    actual_set = frozenset(entry_paths)
    if actual_set != expected_entries:
        missing = sorted(expected_entries - actual_set)
        unexpected = sorted(actual_set - expected_entries)
        raise ReleaseBundleError(
            f"Unexpected VPK contents in {path}: missing={missing}, unexpected={unexpected}"
        )

    return entry_paths


def verify_dist_bundle(
    dist_dir: Path | str,
    *,
    expected_vpk_entries: frozenset[str] = EXPECTED_VPK_ENTRIES,
) -> dict[str, str]:
    """Verify all 3 release assets, SHA-256 digests, and VPK integrity in ``dist_dir``."""
    root = Path(dist_dir)
    if not root.is_dir():
        raise ReleaseBundleError(f"Release dist directory does not exist: {root}")

    for filename in ALL_RELEASE_ASSETS:
        asset_path = root / filename
        if not asset_path.is_file():
            raise ReleaseBundleError(f"Missing required release asset: {asset_path}")
        if asset_path.stat().st_size == 0:
            raise ReleaseBundleError(f"Required release asset is empty: {asset_path}")

    sums_path = root / CHECKSUMS_ASSET_NAME
    declared = parse_checksums_file(sums_path)

    expected_assets = set(RELEASE_BINARY_ASSETS)
    declared_assets = set(declared.keys())
    if declared_assets != expected_assets:
        missing = sorted(expected_assets - declared_assets)
        unexpected = sorted(declared_assets - expected_assets)
        raise ReleaseBundleError(
            f"{CHECKSUMS_ASSET_NAME} asset mismatch: missing={missing}, unexpected={unexpected}"
        )

    for filename in RELEASE_BINARY_ASSETS:
        actual_digest = compute_sha256(root / filename)
        expected_digest = declared[filename]
        if actual_digest != expected_digest:
            raise ReleaseBundleError(
                f"SHA-256 checksum mismatch for {filename}: "
                f"expected {expected_digest}, got {actual_digest}"
            )

    verify_vpk_bundle(root / VPK_ASSET_NAME, expected_entries=expected_vpk_entries)
    return declared


def verify_release_workflow(workflow_path: Path | str) -> None:
    """Validate ``.github/workflows/release.yml`` structure, triggers, runner, and asset contract."""
    path = Path(workflow_path)
    if not path.is_file():
        raise ReleaseBundleError(f"Release workflow file does not exist: {path}")

    try:
        raw_text = path.read_text(encoding="utf-8")
    except (UnicodeDecodeError, OSError) as exc:
        raise ReleaseBundleError(f"Failed to read workflow file {path}: {exc}") from exc
    if not raw_text.strip():
        raise ReleaseBundleError(f"Release workflow file is empty: {path}")
    if "\t" in raw_text:
        raise ReleaseBundleError(f"Release workflow contains tab indentation: {path}")

    active_text = "\n".join(
        line for line in raw_text.splitlines() if not line.lstrip().startswith("#")
    )

    # Optional full YAML parse when PyYAML is available in the environment.
    try:
        import yaml  # type: ignore[import-untyped]
    except ImportError:
        yaml = None

    if yaml is not None:
        try:
            parsed = yaml.safe_load(raw_text)
        except Exception as exc:  # pragma: no cover - PyYAML parse error
            raise ReleaseBundleError(f"Invalid YAML in {path}: {exc}") from exc
        if not isinstance(parsed, dict):
            raise ReleaseBundleError(f"Workflow root must be a YAML mapping: {path}")

    if _SECRET_LITERAL_RE.search(raw_text):
        raise ReleaseBundleError(f"Hardcoded token detected in workflow: {path}")

    urls = _URL_RE.findall(raw_text)
    if urls:
        raise ReleaseBundleError(f"Unexpected network URL(s) in release workflow: {urls}")

    # Validate required workflow triggers (`push.tags: ["v*"]` and `workflow_dispatch`).
    if not re.search(r"(?m)^on:\s*$", raw_text):
        raise ReleaseBundleError("Workflow must define an 'on:' trigger block")
    if not re.search(r"(?m)^\s+push:\s*$", raw_text):
        raise ReleaseBundleError("Workflow must trigger on 'push'")
    if not re.search(r'(?m)^\s+tags:\s*\n\s+-\s+["\']?v\*["\']?\s*$', raw_text):
        raise ReleaseBundleError("Workflow push trigger must match tags 'v*'")
    if not re.search(r"(?m)^\s+workflow_dispatch:", raw_text):
        raise ReleaseBundleError("Workflow must support 'workflow_dispatch' dry-runs")

    # Validate least-privilege permissions (`contents: write`, no `write-all`).
    if re.search(r"(?m)^\s*permissions:\s*write-all\b", raw_text):
        raise ReleaseBundleError("Workflow must not use 'permissions: write-all'")
    if not re.search(r"(?m)^\s+contents:\s*write\s*$", raw_text):
        raise ReleaseBundleError("Workflow must declare 'permissions: contents: write'")

    # Validate Windows runner.
    if not re.search(r"(?m)^\s+runs-on:\s*windows-latest\s*$", raw_text):
        raise ReleaseBundleError("Release job must run on 'windows-latest'")

    # Validate exact 3 release assets appear in non-comment workflow lines.
    for asset_name in ALL_RELEASE_ASSETS:
        if asset_name not in active_text:
            raise ReleaseBundleError(
                f"Release workflow missing required asset filename: {asset_name!r}"
            )

    # Validate VPK packaging, fail-fast pwsh, checksum generation/verification, and guards.
    required_snippets = (
        (
            "$PSNativeCommandUseErrorActionPreference = $true",
            "Workflow pwsh steps must enable $PSNativeCommandUseErrorActionPreference = $true",
        ),
        ("tools/pack_vpk.py", "Workflow must pack hero_damage_indicator.vpk via tools/pack_vpk.py"),
        (
            "tools/verify_release_bundle.py --generate-sums",
            "Workflow must generate SHA256SUMS.txt via tools/verify_release_bundle.py",
        ),
        (
            "tools/verify_release_bundle.py --verify-dist",
            "Workflow must verify dist/ via tools/verify_release_bundle.py",
        ),
        (
            "github.event_name == 'workflow_dispatch'",
            "Workflow must guard dry-run artifact upload to workflow_dispatch",
        ),
        (
            "github.event_name == 'push' && startsWith(github.ref, 'refs/tags/v')",
            "Workflow must guard GitHub Release publishing to push events on refs/tags/v*",
        ),
    )
    for snippet, error_msg in required_snippets:
        if snippet not in active_text:
            raise ReleaseBundleError(error_msg)


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Generate and verify Windows release bundle artifacts, VPK v2 integrity, "
            "SHA256SUMS.txt digests, and .github/workflows/release.yml invariants."
        )
    )
    parser.add_argument(
        "--generate-sums",
        dest="generate_sums_dir",
        type=Path,
        metavar="DIST_DIR",
        help="Generate SHA256SUMS.txt for the release binaries in DIST_DIR.",
    )
    parser.add_argument(
        "--verify-dist",
        dest="verify_dist_dir",
        type=Path,
        metavar="DIST_DIR",
        help="Verify all 3 release assets, SHA256SUMS.txt, and VPK integrity in DIST_DIR.",
    )
    parser.add_argument(
        "--verify-vpk",
        dest="verify_vpk_path",
        type=Path,
        metavar="VPK_PATH",
        help="Verify VPK v2 structure, CRC32 checksums, and Spectator-only payload.",
    )
    parser.add_argument(
        "--check-workflow",
        dest="check_workflow_path",
        type=Path,
        metavar="WORKFLOW_PATH",
        help="Validate .github/workflows/release.yml triggers, runner, permissions, and assets.",
    )
    return parser


def main(argv: Sequence[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    if not any(
        (
            args.generate_sums_dir,
            args.verify_dist_dir,
            args.verify_vpk_path,
            args.check_workflow_path,
        )
    ):
        parser.print_help(sys.stderr)
        return 2

    try:
        if args.generate_sums_dir is not None:
            sums_path = generate_checksums(args.generate_sums_dir)
            print(f"Generated {sums_path}")
        if args.verify_vpk_path is not None:
            entries = verify_vpk_bundle(args.verify_vpk_path)
            print(f"Verified VPK {args.verify_vpk_path} ({len(entries)} entries)")
        if args.verify_dist_dir is not None:
            digests = verify_dist_bundle(args.verify_dist_dir)
            print(
                f"Verified release bundle in {args.verify_dist_dir} "
                f"({len(digests)} binary digests + VPK CRC32 OK)"
            )
        if args.check_workflow_path is not None:
            verify_release_workflow(args.check_workflow_path)
            print(f"Verified release workflow {args.check_workflow_path}")
    except ReleaseBundleError as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
