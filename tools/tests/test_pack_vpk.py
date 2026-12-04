"""Unit tests for tools/pack_vpk.py (VPK v2 packer, inspector, verifier, extractor)."""

from __future__ import annotations

import contextlib
import hashlib
import io
from pathlib import Path
import struct
import tempfile
import unittest
import zlib

from tools import pack_vpk


class TestPackVpk(unittest.TestCase):
    """Verify VPK v2 binary format, CRC32 integrity, determinism, and round-trip behavior."""

    PANORAMA_FILES: dict[str, bytes] = {
        "panorama/layout/hud_spectate_bar.vxml_c": b"\x00\x01VXML_SPECTATE_BAR" * 16,
        "panorama/layout/custom/hdi_highlight.vxml_c": b"\x00\x02VXML_HIGHLIGHT" * 12,
        "panorama/styles/custom/hdi_highlight.vcss_c": b"\x00\x03VCSS_HIGHLIGHT" * 20,
        "panorama/scripts/custom/hdi_bridge.vjs_c": b"\x00\x04VJS_BRIDGE_CODE" * 24,
    }

    def _populate_dir(self, root: Path, files: dict[str, bytes]) -> None:
        for rel_path, content in files.items():
            target = root / rel_path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(content)

    def test_vpk_v2_header_structure(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            src_dir = tmp_path / "src"
            vpk_path = tmp_path / "hero_damage_indicator.vpk"
            self._populate_dir(src_dir, self.PANORAMA_FILES)

            pack_vpk.pack_directory(src_dir, vpk_path)

            raw = vpk_path.read_bytes()
            self.assertGreater(len(raw), pack_vpk.VPK_HEADER_SIZE)

            (
                signature,
                version,
                tree_size,
                file_data_section_size,
                archive_md5_section_size,
                other_md5_section_size,
                signature_section_size,
            ) = struct.unpack("<7I", raw[:28])

            expected_data_size = sum(len(data) for data in self.PANORAMA_FILES.values())
            self.assertEqual(signature, 0x55AA1234)
            self.assertEqual(version, 2)
            self.assertGreater(tree_size, 0)
            self.assertEqual(file_data_section_size, expected_data_size)
            self.assertEqual(archive_md5_section_size, 0)
            self.assertEqual(other_md5_section_size, 0)
            self.assertEqual(signature_section_size, 0)
            self.assertEqual(len(raw), 28 + tree_size + file_data_section_size)

            parsed_header = pack_vpk.read_vpk_header(vpk_path)
            self.assertEqual(parsed_header.signature, 0x55AA1234)
            self.assertEqual(parsed_header.version, 2)
            self.assertEqual(parsed_header.tree_size, tree_size)
            self.assertEqual(parsed_header.file_data_section_size, expected_data_size)

    def test_roundtrip_pack_list_extract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            src_dir = tmp_path / "src"
            vpk_path = tmp_path / "hero_damage_indicator.vpk"
            out_dir = tmp_path / "extracted"
            self._populate_dir(src_dir, self.PANORAMA_FILES)

            pack_vpk.pack_directory(src_dir, vpk_path)

            listed = pack_vpk.list_vpk(vpk_path, verify_crc=True)
            self.assertEqual(listed, sorted(self.PANORAMA_FILES.keys()))

            extracted_paths = pack_vpk.extract_vpk(vpk_path, out_dir, verify_crc=True)
            self.assertEqual(len(extracted_paths), len(self.PANORAMA_FILES))

            for rel_path, expected_bytes in self.PANORAMA_FILES.items():
                extracted_file = out_dir / rel_path
                self.assertTrue(extracted_file.is_file(), f"Missing extracted file: {rel_path}")
                self.assertEqual(extracted_file.read_bytes(), expected_bytes)

    def test_crc32_checksum_matches_payload(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            src_dir = tmp_path / "src"
            vpk_path = tmp_path / "hero_damage_indicator.vpk"
            out_dir = tmp_path / "extracted"
            self._populate_dir(src_dir, self.PANORAMA_FILES)

            pack_vpk.pack_directory(src_dir, vpk_path)
            header, entries = pack_vpk.read_vpk_entries(vpk_path)

            self.assertEqual(len(entries), len(self.PANORAMA_FILES))
            for entry in entries:
                expected_data = self.PANORAMA_FILES[entry.path]
                expected_crc = zlib.crc32(expected_data) & 0xFFFFFFFF
                self.assertEqual(entry.crc, expected_crc)
                self.assertEqual(entry.archive_index, 0x7FFF)
                self.assertEqual(entry.terminator, 0xFFFF)
                self.assertEqual(entry.preload_bytes, 0)
                self.assertEqual(entry.entry_length, len(expected_data))

            # Flip 1 bit in the embedded payload section and verify tamper detection.
            tampered = bytearray(vpk_path.read_bytes())
            payload_start = pack_vpk.VPK_HEADER_SIZE + header.tree_size
            tampered[payload_start] ^= 0x01
            tampered_path = tmp_path / "tampered.vpk"
            tampered_path.write_bytes(bytes(tampered))

            with self.assertRaises(pack_vpk.VpkError):
                pack_vpk.verify_vpk(tampered_path)

            with self.assertRaises(pack_vpk.VpkError):
                pack_vpk.extract_vpk(tampered_path, out_dir, verify_crc=True)

    def test_deterministic_output(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            src_a = tmp_path / "src_a"
            src_b = tmp_path / "src_b"
            vpk_a = tmp_path / "a.vpk"
            vpk_b = tmp_path / "b.vpk"

            items = list(self.PANORAMA_FILES.items())
            self._populate_dir(src_a, dict(items))
            self._populate_dir(src_b, dict(reversed(items)))

            pack_vpk.pack_directory(src_a, vpk_a)
            pack_vpk.pack_directory(src_b, vpk_b)

            digest_a = hashlib.sha256(vpk_a.read_bytes()).hexdigest()
            digest_b = hashlib.sha256(vpk_b.read_bytes()).hexdigest()
            self.assertEqual(digest_a, digest_b)

    def test_root_level_and_extensionless_files(self) -> None:
        root_files = {
            "README": b"no extension at root",
            ".hidden": b"leading dotfile at root",
            "addoninfo.txt": b"root text file",
            "nested/dir/NOEXT": b"no extension in subdir",
            "nested/dir/multi.dot.vjs_c": b"multiple dots",
        }
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            src_dir = tmp_path / "src"
            vpk_path = tmp_path / "root_edge_cases.vpk"
            out_dir = tmp_path / "out"
            self._populate_dir(src_dir, root_files)

            pack_vpk.pack_directory(src_dir, vpk_path)

            # Verify canonical VPK space sentinels exist in the tree bytes.
            header, entries = pack_vpk.read_vpk_entries(vpk_path)
            raw_tree = vpk_path.read_bytes()[
                pack_vpk.VPK_HEADER_SIZE : pack_vpk.VPK_HEADER_SIZE + header.tree_size
            ]
            self.assertIn(b" \x00", raw_tree)
            self.assertEqual(sorted(e.path for e in entries), sorted(root_files.keys()))

            pack_vpk.extract_vpk(vpk_path, out_dir, verify_crc=True)
            for rel_path, expected in root_files.items():
                self.assertEqual((out_dir / rel_path).read_bytes(), expected)

    def test_cli_pack_list_verify_extract(self) -> None:
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            src_dir = tmp_path / "src"
            vpk_path = tmp_path / "dist" / "mod.vpk"
            out_dir = tmp_path / "out"
            self._populate_dir(src_dir, self.PANORAMA_FILES)

            stdout = io.StringIO()
            with contextlib.redirect_stdout(stdout):
                rc = pack_vpk.main([str(src_dir), str(vpk_path)])
            self.assertEqual(rc, 0)
            self.assertTrue(vpk_path.is_file())

            list_out = io.StringIO()
            with contextlib.redirect_stdout(list_out):
                rc = pack_vpk.main(["--list", str(vpk_path)])
            self.assertEqual(rc, 0)
            self.assertEqual(
                list_out.getvalue().strip().splitlines(),
                sorted(self.PANORAMA_FILES.keys()),
            )

            verify_out = io.StringIO()
            with contextlib.redirect_stdout(verify_out):
                rc = pack_vpk.main(["--verify", str(vpk_path)])
            self.assertEqual(rc, 0)

            extract_out = io.StringIO()
            with contextlib.redirect_stdout(extract_out):
                rc = pack_vpk.main(["--extract", str(vpk_path), "--output", str(out_dir)])
            self.assertEqual(rc, 0)
            for rel_path, expected in self.PANORAMA_FILES.items():
                self.assertEqual((out_dir / rel_path).read_bytes(), expected)

    def test_extract_rejects_path_traversal(self) -> None:
        # Hand-craft a VPK v2 archive whose directory entry attempts '../escape.txt'.
        payload = b"malicious"
        crc = zlib.crc32(payload) & 0xFFFFFFFF
        tree = (
            b"txt\x00"
            b"..\x00"
            b"escape\x00"
            + struct.pack(
                pack_vpk.VPK_ENTRY_FORMAT,
                crc,
                0,
                pack_vpk.VPK_EMBEDDED_ARCHIVE_INDEX,
                0,
                len(payload),
                pack_vpk.VPK_ENTRY_TERMINATOR,
            )
            + b"\x00\x00\x00"
        )
        header = pack_vpk.VpkHeader(
            signature=pack_vpk.VPK_SIGNATURE,
            version=pack_vpk.VPK_VERSION,
            tree_size=len(tree),
            file_data_section_size=len(payload),
            archive_md5_section_size=0,
            other_md5_section_size=0,
            signature_section_size=0,
        )
        with tempfile.TemporaryDirectory() as tmp:
            tmp_path = Path(tmp)
            vpk_path = tmp_path / "traversal.vpk"
            vpk_path.write_bytes(header.pack() + tree + payload)
            out_dir = tmp_path / "extract"

            with self.assertRaises(pack_vpk.VpkError):
                pack_vpk.extract_vpk(vpk_path, out_dir, verify_crc=True)
            self.assertFalse((tmp_path / "escape.txt").exists())


if __name__ == "__main__":
    unittest.main()
