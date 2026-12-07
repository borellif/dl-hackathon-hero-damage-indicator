"""Automated verification tests for root README.md (HDI-014)."""

from __future__ import annotations

import re
import unittest
from pathlib import Path

REPO_ROOT = Path(__file__).resolve().parents[2]
README_PATH = REPO_ROOT / "README.md"

MARKDOWN_LINK_RE = re.compile(r"!?\[[^\]]*\]\(([^)]+)\)")
MERMAID_BLOCK_RE = re.compile(r"```mermaid\s*\n(.*?)```", re.DOTALL)

SUPPORTED_MERMAID_HEADERS = (
    "flowchart TD",
    "flowchart LR",
    "graph TD",
    "graph LR",
    "sequenceDiagram",
    "stateDiagram-v2",
    "stateDiagram",
    "classDiagram",
    "erDiagram",
    "xychart-beta",
)


class ReadmeVerificationTests(unittest.TestCase):
    def setUp(self) -> None:
        self.assertTrue(README_PATH.is_file(), "Root README.md must exist")
        self.text = README_PATH.read_text(encoding="utf-8")

    def test_contains_all_seven_locked_sections(self) -> None:
        required_headings = (
            "# Deadlock Hero Damage Indicator",
            "## Why It Exists & Visual Showcase",
            "## 2-Step Quick Start",
            "Safety, Privacy",
            "## 2-Minute Hackathon Reviewer Walkthrough",
            "## Architecture & Developer Setup",
            "## Scope, Limitations & Post-MVP Roadmap",
        )
        for heading in required_headings:
            self.assertIn(heading, self.text, f"Missing required README section: {heading}")

    def test_all_relative_links_and_images_resolve_to_existing_files(self) -> None:
        links = MARKDOWN_LINK_RE.findall(self.text)
        self.assertGreater(len(links), 0, "Expected markdown links/images in README.md")

        for raw_target in links:
            target = raw_target.strip().split()[0]
            if target.startswith(("http://", "https://", "mailto:", "#")):
                continue
            path_part = target.split("#", 1)[0]
            if not path_part:
                continue
            resolved = (REPO_ROOT / path_part).resolve()
            self.assertTrue(
                resolved.exists(),
                f"Broken relative link or image in README.md: {raw_target} -> {resolved}",
            )

    def test_references_all_required_screenshots_and_canonical_docs(self) -> None:
        required_paths = (
            "docs/screenshots/hero-teamfight.gif",
            "docs/screenshots/hero-teamfight-circle.gif",
            "docs/screenshots/before-after-top-bar.png",
            "docs/screenshots/layering-killstreak-lowhp.png",
            "docs/screenshots/helper-status-window.png",
            "docs/screenshots/escape-menu-entry.png",
            "docs/screenshots/settings-modal.png",
            "GLOSSARY.md",
            "docs/adr/0001-spectator-only-in-game-mod.md",
            "docs/TEST_PLAN.md",
            "docs/SHOWCASE_PLAN.md",
            "docs/backlog/README.md",
            "LICENSE",
        )
        for rel_path in required_paths:
            self.assertIn(rel_path, self.text, f"README.md must reference {rel_path}")

    def test_required_trust_and_licensing_keywords_present(self) -> None:
        required_keywords = (
            "127.0.0.1",
            "SHA256SUMS.txt",
            "SmartScreen",
            "api.deadlock-api.com",
            "steamcontent.com",
            "All Rights Reserved",
            "hero_damage_indicator.vpk",
            "hdi-helper-windows-x64.exe",
            "Deadlock Mod Manager",
        )
        for keyword in required_keywords:
            self.assertIn(keyword, self.text, f"Missing required trust/install keyword: {keyword}")

        # Must never claim the project itself is MIT-licensed (only third-party `haste` is MIT).
        self.assertNotIn("licensed under the MIT License.\n", self.text.split("Third-Party Attribution")[0])

    def test_mermaid_diagram_uses_supported_type_and_no_html_tags(self) -> None:
        blocks = MERMAID_BLOCK_RE.findall(self.text)
        self.assertGreaterEqual(len(blocks), 1, "README.md must include a Mermaid architecture diagram")
        for block in blocks:
            first_line = next((line.strip() for line in block.splitlines() if line.strip()), "")
            self.assertTrue(
                any(first_line.startswith(header) for header in SUPPORTED_MERMAID_HEADERS),
                f"Unsupported Mermaid diagram header: {first_line!r}",
            )
            self.assertNotRegex(
                block,
                r"</?(?:br|b|i|span|div|small)\b",
                "Mermaid node labels must not contain HTML tags",
            )


if __name__ == "__main__":
    unittest.main()
