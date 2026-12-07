"""Automated verification tests for Hackathon Showcase visuals (HDI-013)."""

from __future__ import annotations

from pathlib import Path
import struct
import subprocess
import unittest

REPO_ROOT = Path(__file__).resolve().parents[2]
SCREENSHOTS_DIR = REPO_ROOT / "docs" / "screenshots"

MAX_GIF_BYTES = 10 * 1024 * 1024  # 10 MB GitHub inline rendering limit
PNG_SIGNATURE = b"\x89PNG\r\n\x1a\n"
GIF_SIGNATURES = (b"GIF89a", b"GIF87a")

REQUIRED_GIFS = (
    "hero-teamfight.gif",
    "hero-teamfight-circle.gif",
)
REQUIRED_PNGS = (
    "before-after-top-bar.png",
    "layering-killstreak-lowhp.png",
    "helper-status-window.png",
    "escape-menu-entry.png",
    "settings-modal.png",
)
FORBIDDEN_MEDIA_SUFFIXES = frozenset({".mp4", ".mkv", ".avi", ".dem"})


def _read_png_dimensions(path: Path) -> tuple[int, int]:
    """Return (width, height) from a PNG file's IHDR chunk after validating signature."""
    header = path.read_bytes()[:24]
    if len(header) < 24:
        raise AssertionError(f"{path.name} is truncated ({len(header)} bytes)")
    if header[:8] != PNG_SIGNATURE:
        raise AssertionError(f"{path.name} does not have a valid PNG signature")
    if header[12:16] != b"IHDR":
        raise AssertionError(f"{path.name} is missing leading IHDR chunk")
    width, height = struct.unpack(">II", header[16:24])
    return width, height


def _read_gif_dimensions(path: Path) -> tuple[int, int]:
    """Return (width, height) from a GIF logical screen descriptor."""
    header = path.read_bytes()[:10]
    if len(header) < 10:
        raise AssertionError(f"{path.name} is truncated ({len(header)} bytes)")
    if header[:6] not in GIF_SIGNATURES:
        raise AssertionError(f"{path.name} does not have a valid GIF89a/GIF87a header")
    width, height = struct.unpack("<HH", header[6:10])
    return width, height


class ShowcaseMediaTests(unittest.TestCase):
    def test_required_files_exist(self) -> None:
        self.assertTrue(
            SCREENSHOTS_DIR.is_dir(),
            f"Missing showcase screenshots directory: {SCREENSHOTS_DIR}",
        )
        for filename in (*REQUIRED_GIFS, *REQUIRED_PNGS):
            path = SCREENSHOTS_DIR / filename
            self.assertTrue(path.is_file(), f"Missing required showcase asset: {path}")

    def test_hero_teamfight_gifs_valid_and_under_10mb(self) -> None:
        for filename in REQUIRED_GIFS:
            gif_path = SCREENSHOTS_DIR / filename
            self.assertTrue(gif_path.is_file(), f"Missing {gif_path}")

            size_bytes = gif_path.stat().st_size
            self.assertGreater(size_bytes, 0, f"{gif_path.name} is empty")
            self.assertLessEqual(
                size_bytes,
                MAX_GIF_BYTES,
                f"{gif_path.name} is {size_bytes:,} bytes, exceeding the 10 MB ({MAX_GIF_BYTES:,} bytes) GitHub cap",
            )

            width, height = _read_gif_dimensions(gif_path)
            self.assertGreater(width, 0, f"{gif_path.name} has zero width")
            self.assertGreater(height, 0, f"{gif_path.name} has zero height")

    def test_required_pngs_have_valid_headers_and_dimensions(self) -> None:
        for filename in REQUIRED_PNGS:
            png_path = SCREENSHOTS_DIR / filename
            self.assertTrue(png_path.is_file(), f"Missing {png_path}")
            self.assertGreater(png_path.stat().st_size, 0, f"{filename} is empty")

            width, height = _read_png_dimensions(png_path)
            self.assertGreater(width, 0, f"{filename} has zero width")
            self.assertGreater(height, 0, f"{filename} has zero height")

    def test_no_raw_video_or_replay_files_committed(self) -> None:
        docs_dir = REPO_ROOT / "docs"
        forbidden_in_docs = [
            p.relative_to(REPO_ROOT).as_posix()
            for p in docs_dir.rglob("*")
            if p.is_file() and p.suffix.lower() in FORBIDDEN_MEDIA_SUFFIXES
        ]
        self.assertEqual(
            forbidden_in_docs,
            [],
            f"Forbidden raw media/replay files found under docs/: {forbidden_in_docs}",
        )

        result = subprocess.run(
            ["git", "ls-files"],
            cwd=REPO_ROOT,
            capture_output=True,
            text=True,
            check=False,
        )
        if result.returncode == 0:
            tracked_forbidden = [
                line
                for line in result.stdout.splitlines()
                if Path(line).suffix.lower() in FORBIDDEN_MEDIA_SUFFIXES
            ]
            self.assertEqual(
                tracked_forbidden,
                [],
                f"Forbidden raw media/replay files tracked in git: {tracked_forbidden}",
            )


if __name__ == "__main__":
    unittest.main()
