"""Automated structure, compilation-parity, and spec tests for mod/panorama/ (HDI-007)."""

from __future__ import annotations

from pathlib import Path
import re
import shutil
import struct
import subprocess
import tempfile
import unittest
import xml.etree.ElementTree as ET

from tools import build_vpk, pack_vpk

REPO_ROOT = Path(__file__).resolve().parents[2]
PANORAMA_SRC_DIR = REPO_ROOT / "mod" / "panorama"
PANORAMA_COMPILED_ROOT = REPO_ROOT / "mod" / "compiled"
PANORAMA_COMPILED_DIR = PANORAMA_COMPILED_ROOT / "panorama"

EXPECTED_SOURCE_FILES = sorted(
    [
        "layout/hud_spectate_bar.xml",
        "layout/custom/hdi_highlight.xml",
        "layout/custom/hdi_settings.xml",
        "styles/custom/hdi_highlight.css",
        "styles/custom/hdi_settings.css",
        "scripts/custom/hdi_bridge.js",
    ]
)

EXPECTED_COMPILED_FILES = sorted(
    [
        "layout/hud_spectate_bar.vxml_c",
        "layout/custom/hdi_highlight.vxml_c",
        "layout/custom/hdi_settings.vxml_c",
        "styles/custom/hdi_highlight.vcss_c",
        "styles/custom/hdi_settings.vcss_c",
        "scripts/custom/hdi_bridge.vjs_c",
    ]
)


class PanoramaModStructureTests(unittest.TestCase):
    def test_exact_six_source_files_and_no_top_bar_overrides(self) -> None:
        actual = sorted(
            p.relative_to(PANORAMA_SRC_DIR).as_posix()
            for p in PANORAMA_SRC_DIR.rglob("*")
            if p.is_file()
        )
        self.assertEqual(actual, EXPECTED_SOURCE_FILES)
        for rel_path in actual:
            self.assertNotIn("citadel_hud_top_bar", rel_path.lower())

    def test_exact_six_compiled_outputs_with_valid_source2_headers(self) -> None:
        actual = sorted(
            p.relative_to(PANORAMA_COMPILED_DIR).as_posix()
            for p in PANORAMA_COMPILED_DIR.rglob("*")
            if p.is_file()
        )
        self.assertEqual(actual, EXPECTED_COMPILED_FILES)

        for rel_path in actual:
            self.assertNotIn("citadel_hud_top_bar", rel_path.lower())
            compiled_path = PANORAMA_COMPILED_DIR / rel_path
            data = compiled_path.read_bytes()
            self.assertGreater(len(data), 16, f"{rel_path} must not be empty")
            # Source 2 compiled resource header: uint32 file_size, uint16 header_version (12).
            declared_size, header_version = struct.unpack_from("<IH", data, 0)
            self.assertEqual(
                declared_size,
                len(data),
                f"{rel_path} Source 2 resource size header mismatch",
            )
            self.assertEqual(
                header_version,
                12,
                f"{rel_path} expected Source 2 compiled header version 12",
            )

    def test_pack_only_vpk_from_committed_compiled_outputs(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            out_vpk = Path(tmp) / "hero_damage_indicator.vpk"
            config = build_vpk.CompileConfig(
                source_dir=PANORAMA_SRC_DIR,
                compiled_root=PANORAMA_COMPILED_ROOT,
                compiler_path=Path("unused"),
            )
            entries = build_vpk.build_vpk(config, out_vpk, pack_only=True)
            vpk_paths = sorted(entry.path for entry in entries)
            expected_vpk_paths = sorted(f"panorama/{p}" for p in EXPECTED_COMPILED_FILES)
            self.assertEqual(vpk_paths, expected_vpk_paths)
            for path in vpk_paths:
                self.assertNotIn("citadel_hud_top_bar", path.lower())
            pack_vpk.verify_vpk(out_vpk)


class PanoramaXmlAndCssSpecTests(unittest.TestCase):
    def test_hud_spectate_bar_xml_is_valid_and_preserves_stock_controls(self) -> None:
        xml_path = PANORAMA_SRC_DIR / "layout" / "hud_spectate_bar.xml"
        root = ET.parse(xml_path).getroot()
        self.assertEqual(root.tag, "root")

        style_srcs = [el.attrib.get("src", "") for el in root.findall("./styles/include")]
        self.assertIn("s2r://panorama/styles/hud_spectate_bar.vcss", style_srcs)

        script_srcs = [el.attrib.get("src", "") for el in root.findall("./scripts/include")]
        self.assertEqual(script_srcs, ["s2r://panorama/scripts/custom/hdi_bridge.vjs_c"])

        panel_ids = {el.attrib.get("id") for el in root.iter("Panel") if "id" in el.attrib}
        for required_id in ("spectate_target", "camera_section", "fow_view_section"):
            self.assertIn(required_id, panel_ids)

    def test_hdi_settings_xml_and_css_define_wheel_opacity_timers_and_reset(self) -> None:
        xml_path = PANORAMA_SRC_DIR / "layout" / "custom" / "hdi_settings.xml"
        root = ET.parse(xml_path).getroot()
        self.assertEqual(root.tag, "root")

        style_srcs = [el.attrib.get("src", "") for el in root.findall("./styles/include")]
        self.assertEqual(style_srcs, ["s2r://panorama/styles/custom/hdi_settings.vcss_c"])

        all_ids = {el.attrib.get("id") for el in root.iter() if "id" in el.attrib}
        for required_id in (
            "HdiSettingsModal",
            "HdiColorWheel",
            "HdiWheelCursor",
            "HdiPreviewRing",
            "HdiPreviewWedge",
            "HdiPreviewSouls",
            "HdiHexInput",
            "HdiShapeCircleBtn",
            "HdiShapeWedgeBtn",
            "HdiValueTrack",
            "HdiAlphaTrack",
            "HdiHoldTrack",
            "HdiFadeTrack",
            "HdiMinDamageTrack",
            "HdiMinDamageReadout",
            "HdiMinDamageMinusBtn",
            "HdiMinDamagePlusBtn",
            "HdiResetDefaultsBtn",
            "HdiSettingsCloseBtn",
            "HdiTestFadeBtn",
        ):
            self.assertIn(required_id, all_ids)

        css_text = (PANORAMA_SRC_DIR / "styles" / "custom" / "hdi_settings.css").read_text(
            encoding="utf-8"
        )
        self.assertIn(".HdiColorWheel", css_text)
        self.assertIn(".HdiSettingsModal", css_text)
        self.assertIn("border-radius: 50%", css_text)
        self.assertNotIn("box-shadow", css_text)

    def test_hdi_highlight_xml_is_valid_and_non_interactive(self) -> None:
        xml_path = PANORAMA_SRC_DIR / "layout" / "custom" / "hdi_highlight.xml"
        root = ET.parse(xml_path).getroot()
        self.assertEqual(root.tag, "root")

        style_srcs = [el.attrib.get("src", "") for el in root.findall("./styles/include")]
        self.assertEqual(style_srcs, ["s2r://panorama/styles/custom/hdi_highlight.vcss_c"])

        root_panel = root.find("./Panel")
        self.assertIsNotNone(root_panel)
        assert root_panel is not None
        self.assertEqual(root_panel.attrib.get("hittest"), "false")
        self.assertEqual(root_panel.attrib.get("hittestchildren"), "false")

        ring_panel = root.find(".//Panel[@id='HdiPortraitRing']")
        self.assertIsNotNone(ring_panel)
        assert ring_panel is not None
        self.assertEqual(ring_panel.attrib.get("hittest"), "false")

    def test_hdi_highlight_css_matches_wf007_visual_spec(self) -> None:
        css_text = (PANORAMA_SRC_DIR / "styles" / "custom" / "hdi_highlight.css").read_text(
            encoding="utf-8"
        )
        self.assertIn("3px solid #FF5A00", css_text)
        self.assertIn("border-radius: 50%", css_text)
        self.assertIn("background-color: #FF5A0040", css_text)
        self.assertNotIn("box-shadow", css_text)
        self.assertIn("@keyframes 'HdiFadeOut'", css_text)
        self.assertIn("animation-name: HdiFadeOut", css_text)
        self.assertIn("animation-duration: 0.35s", css_text)
        self.assertIn("animation-iteration-count: 1", css_text)
        self.assertIn(".HdiActive", css_text)
        self.assertIn(".HdiFadeOut", css_text)
        self.assertIn(".HdiInstantClear", css_text)
        # Steady highlight while active: no infinite pulsing animation.
        self.assertNotIn("animation-iteration-count: infinite", css_text)


class PanoramaBridgeScriptTests(unittest.TestCase):
    def setUp(self) -> None:
        self.js_path = PANORAMA_SRC_DIR / "scripts" / "custom" / "hdi_bridge.js"
        self.js_text = self.js_path.read_text(encoding="utf-8")

    def test_strict_loopback_only_bridge_url(self) -> None:
        urls = re.findall(r"https?://[^\s\"']+", self.js_text)
        self.assertEqual(urls, ["http://127.0.0.1:18791"])

    def test_spectator_only_guard_and_active_play_exclusions(self) -> None:
        for spec_cls in ("spec_mode", "TeamSpectator", "replay_playback"):
            self.assertIn(f'"{spec_cls}"', self.js_text)
        for blocked_cls in ("connectedToHideout", "connectedToHeroTesting", "connectedToTutorial"):
            self.assertIn(f'"{blocked_cls}"', self.js_text)

    def test_polling_rates_and_bridge_protocol_fields(self) -> None:
        self.assertIn("POLL_INTERVAL_SEC = 0.1", self.js_text)
        self.assertIn("HEARTBEAT_INTERVAL_SEC = 0.25", self.js_text)
        self.assertIn("SLOT_COUNT = 12", self.js_text)
        self.assertIn('"/slot/"', self.js_text)
        self.assertIn('"/heartbeat?clock="', self.js_text)
        self.assertIn('"/settings?color="', self.js_text)
        self.assertIn('"/settings/rg?t="', self.js_text)
        self.assertIn('"/settings/ba?t="', self.js_text)
        self.assertIn('"/settings/timing?t="', self.js_text)
        self.assertIn('"/settings/filter?t="', self.js_text)
        self.assertIn('"&alpha="', self.js_text)
        self.assertIn('"&hold_ms="', self.js_text)
        self.assertIn('"&fade_ms="', self.js_text)
        self.assertIn('"&shape="', self.js_text)
        self.assertIn('"&min_damage="', self.js_text)
        self.assertIn('"&reset=1"', self.js_text)
        self.assertIn("file://{resources}/layout/custom/hdi_settings.xml", self.js_text)
        self.assertIn("FeedbackRow", self.js_text)
        self.assertIn("HdiEscSettingsBtn", self.js_text)
        self.assertIn("Hero Damage Indicator Settings", self.js_text)
        self.assertIn("DEFAULT_HOLD_MS = 650", self.js_text)
        self.assertIn("DEFAULT_FADE_MS = 350", self.js_text)
        self.assertIn('DEFAULT_SHAPE = "wedge"', self.js_text)
        self.assertIn('"&slots="', self.js_text)
        self.assertIn('"&heroes="', self.js_text)
        self.assertIn('"&dead="', self.js_text)
        self.assertIn('"&t="', self.js_text)
        self.assertIn("ImageLoaded", self.js_text)
        self.assertIn("file://{resources}/layout/custom/hdi_highlight.xml", self.js_text)
        self.assertIn('BHasClass("Dead")', self.js_text)
        self.assertIn("#FF5A00", self.js_text)
        self.assertIn("0.35s", self.js_text)
        self.assertIn("HdiFadeOut", self.js_text)

    def test_node_syntax_check_if_available(self) -> None:
        node = shutil.which("node")
        if node is None:
            self.skipTest("node is not installed in this environment")
        result = subprocess.run(
            [node, "--check", str(self.js_path)],
            capture_output=True,
            text=True,
            check=False,
        )
        self.assertEqual(
            result.returncode,
            0,
            f"node --check failed:\n{result.stdout}\n{result.stderr}",
        )


if __name__ == "__main__":
    unittest.main()
