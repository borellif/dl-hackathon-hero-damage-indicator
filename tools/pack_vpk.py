#!/usr/bin/env python3
"""Pure-Python VPK v2 packer, inspector, verifier, and extractor.

Implements Valve's single-file VPK version 2 format using only the Python 3
standard library, with deterministic sorted directory tree encoding so builds
are byte-for-byte reproducible.
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
import io
from pathlib import Path, PurePosixPath
import struct
import sys
from typing import BinaryIO
import zlib

VPK_SIGNATURE = 0x55AA1234
VPK_VERSION = 2
VPK_HEADER_FORMAT = "<7I"
VPK_HEADER_SIZE = struct.calcsize(VPK_HEADER_FORMAT)  # 28 bytes
VPK_ENTRY_FORMAT = "<IHHIIH"
VPK_ENTRY_SIZE = struct.calcsize(VPK_ENTRY_FORMAT)  # 18 bytes
VPK_EMBEDDED_ARCHIVE_INDEX = 0x7FFF
VPK_ENTRY_TERMINATOR = 0xFFFF
VPK_EMPTY_TOKEN = " "


class VpkError(ValueError):
    """Raised when a VPK archive is malformed, corrupted, or unsafe."""


@dataclass(frozen=True)
class VpkHeader:
    """28-byte Valve VPK v2 archive header."""

    signature: int
    version: int
    tree_size: int
    file_data_section_size: int
    archive_md5_section_size: int
    other_md5_section_size: int
    signature_section_size: int

    def pack(self) -> bytes:
        return struct.pack(
            VPK_HEADER_FORMAT,
            self.signature,
            self.version,
            self.tree_size,
            self.file_data_section_size,
            self.archive_md5_section_size,
            self.other_md5_section_size,
            self.signature_section_size,
        )

    @classmethod
    def unpack(cls, raw: bytes) -> VpkHeader:
        if len(raw) != VPK_HEADER_SIZE:
            raise VpkError(
                f"Truncated VPK header: expected {VPK_HEADER_SIZE} bytes, got {len(raw)}"
            )
        fields = struct.unpack(VPK_HEADER_FORMAT, raw)
        header = cls(*fields)
        if header.signature != VPK_SIGNATURE:
            raise VpkError(
                f"Invalid VPK signature: 0x{header.signature:08x} "
                f"(expected 0x{VPK_SIGNATURE:08x})"
            )
        if header.version != VPK_VERSION:
            raise VpkError(
                f"Unsupported VPK version: {header.version} (expected {VPK_VERSION})"
            )
        return header


@dataclass(frozen=True)
class VpkEntry:
    """Metadata for a single file stored inside a VPK v2 archive."""

    path: str
    crc: int
    preload_bytes: int
    archive_index: int
    entry_offset: int
    entry_length: int
    terminator: int = VPK_ENTRY_TERMINATOR
    preload_data: bytes = b""


def _split_vpk_path(rel_posix_path: str) -> tuple[str, str, str]:
    """Split a normalized POSIX relative path into (extension, directory, stem).

    Per Valve's VPK specification, root-level files use a single space ``" "``
    for the directory token, and extensionless files use ``" "`` for the
    extension token so neither collides with the empty-string list terminator.
    """
    posix = PurePosixPath(rel_posix_path)
    if posix.is_absolute() or ".." in posix.parts:
        raise VpkError(f"Unsafe VPK path: {rel_posix_path!r}")

    parent = posix.parent.as_posix()
    directory = VPK_EMPTY_TOKEN if parent in ("", ".") else parent

    name = posix.name
    if not name or name in (".", ".."):
        raise VpkError(f"Invalid VPK filename in path: {rel_posix_path!r}")

    dot_index = name.rfind(".")
    if dot_index > 0 and dot_index < len(name) - 1:
        stem = name[:dot_index]
        ext = name[dot_index + 1 :]
    else:
        stem = name
        ext = VPK_EMPTY_TOKEN

    return ext, directory, stem


def _join_vpk_path(ext: str, directory: str, stem: str) -> str:
    """Reconstruct a normalized POSIX relative path from VPK tree tokens."""
    filename = stem if ext in ("", VPK_EMPTY_TOKEN) else f"{stem}.{ext}"
    if directory in ("", VPK_EMPTY_TOKEN):
        return filename
    return f"{directory}/{filename}"


def _read_cstring(stream: BinaryIO) -> str:
    """Read a null-terminated UTF-8 string from a binary stream."""
    chunks = bytearray()
    while True:
        byte = stream.read(1)
        if not byte:
            raise VpkError("Unexpected EOF while reading VPK directory tree string")
        if byte == b"\x00":
            break
        chunks.extend(byte)
    try:
        return chunks.decode("utf-8")
    except UnicodeDecodeError as exc:
        raise VpkError(f"Invalid UTF-8 in VPK directory tree: {exc}") from exc


def _validate_safe_relative_path(rel_path: str) -> PurePosixPath:
    """Ensure an archive path cannot escape the target extraction directory."""
    if "\\" in rel_path:
        raise VpkError(f"Backslash is not permitted in VPK path: {rel_path!r}")
    posix = PurePosixPath(rel_path)
    if posix.is_absolute() or not posix.parts or any(p in ("", ".", "..") for p in posix.parts):
        raise VpkError(f"Unsafe path in VPK archive: {rel_path!r}")
    return posix


def pack_directory(source_dir: Path | str, output_vpk: Path | str) -> list[VpkEntry]:
    """Pack all files under ``source_dir`` into a deterministic single-file VPK v2 archive.

    Files are ordered deterministically by ``(extension, directory, stem)`` so
    identical input directory trees always produce byte-for-byte identical VPK
    archives.
    """
    src_root = Path(source_dir)
    if not src_root.exists():
        raise FileNotFoundError(f"Source directory does not exist: {src_root}")
    if not src_root.is_dir():
        raise NotADirectoryError(f"Source path is not a directory: {src_root}")

    # Collect files grouped by extension -> directory -> [(stem, rel_posix, data)].
    tree_map: dict[str, dict[str, list[tuple[str, str, bytes]]]] = {}
    file_paths = sorted(
        (p for p in src_root.rglob("*") if p.is_file()),
        key=lambda p: p.relative_to(src_root).as_posix(),
    )

    for file_path in file_paths:
        rel_posix = file_path.relative_to(src_root).as_posix()
        ext, directory, stem = _split_vpk_path(rel_posix)
        data = file_path.read_bytes()
        tree_map.setdefault(ext, {}).setdefault(directory, []).append((stem, rel_posix, data))

    tree_buf = io.BytesIO()
    data_chunks: list[bytes] = []
    entries: list[VpkEntry] = []
    current_offset = 0

    for ext in sorted(tree_map.keys()):
        tree_buf.write(ext.encode("utf-8") + b"\x00")
        dir_map = tree_map[ext]
        for directory in sorted(dir_map.keys()):
            tree_buf.write(directory.encode("utf-8") + b"\x00")
            files_in_dir = sorted(dir_map[directory], key=lambda item: item[0])
            for stem, rel_posix, data in files_in_dir:
                crc = zlib.crc32(data) & 0xFFFFFFFF
                entry_length = len(data)
                entry_offset = current_offset
                current_offset += entry_length

                tree_buf.write(stem.encode("utf-8") + b"\x00")
                tree_buf.write(
                    struct.pack(
                        VPK_ENTRY_FORMAT,
                        crc,
                        0,  # preload_bytes
                        VPK_EMBEDDED_ARCHIVE_INDEX,
                        entry_offset,
                        entry_length,
                        VPK_ENTRY_TERMINATOR,
                    )
                )
                data_chunks.append(data)
                entries.append(
                    VpkEntry(
                        path=rel_posix,
                        crc=crc,
                        preload_bytes=0,
                        archive_index=VPK_EMBEDDED_ARCHIVE_INDEX,
                        entry_offset=entry_offset,
                        entry_length=entry_length,
                        terminator=VPK_ENTRY_TERMINATOR,
                    )
                )
            tree_buf.write(b"\x00")  # End of files in directory
        tree_buf.write(b"\x00")  # End of directories for extension
    tree_buf.write(b"\x00")  # End of extensions

    tree_bytes = tree_buf.getvalue()
    header = VpkHeader(
        signature=VPK_SIGNATURE,
        version=VPK_VERSION,
        tree_size=len(tree_bytes),
        file_data_section_size=current_offset,
        archive_md5_section_size=0,
        other_md5_section_size=0,
        signature_section_size=0,
    )

    out_path = Path(output_vpk)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    with out_path.open("wb") as fp:
        fp.write(header.pack())
        fp.write(tree_bytes)
        for chunk in data_chunks:
            fp.write(chunk)

    return entries


def read_vpk_header(vpk_path: Path | str) -> VpkHeader:
    """Read and validate the 28-byte VPK v2 header from ``vpk_path``."""
    path = Path(vpk_path)
    with path.open("rb") as fp:
        return VpkHeader.unpack(fp.read(VPK_HEADER_SIZE))


def read_vpk_entries(vpk_path: Path | str) -> tuple[VpkHeader, list[VpkEntry]]:
    """Parse the VPK v2 header and directory tree entries from ``vpk_path``."""
    path = Path(vpk_path)
    file_size = path.stat().st_size

    with path.open("rb") as fp:
        header = VpkHeader.unpack(fp.read(VPK_HEADER_SIZE))
        min_expected_size = VPK_HEADER_SIZE + header.tree_size + header.file_data_section_size
        if file_size < min_expected_size:
            raise VpkError(
                f"VPK file is truncated: size {file_size} < expected {min_expected_size}"
            )
        tree_raw = fp.read(header.tree_size)
        if len(tree_raw) != header.tree_size:
            raise VpkError("Truncated VPK directory tree")

    stream = io.BytesIO(tree_raw)
    entries: list[VpkEntry] = []

    while True:
        ext = _read_cstring(stream)
        if ext == "":
            break
        while True:
            directory = _read_cstring(stream)
            if directory == "":
                break
            while True:
                stem = _read_cstring(stream)
                if stem == "":
                    break

                raw_entry = stream.read(VPK_ENTRY_SIZE)
                if len(raw_entry) != VPK_ENTRY_SIZE:
                    raise VpkError(f"Truncated VPK entry metadata for {stem!r}")

                (
                    crc,
                    preload_bytes,
                    archive_index,
                    entry_offset,
                    entry_length,
                    terminator,
                ) = struct.unpack(VPK_ENTRY_FORMAT, raw_entry)

                if terminator != VPK_ENTRY_TERMINATOR:
                    raise VpkError(
                        f"Invalid VPK entry terminator 0x{terminator:04x} "
                        f"(expected 0x{VPK_ENTRY_TERMINATOR:04x})"
                    )

                preload_data = stream.read(preload_bytes) if preload_bytes else b""
                if len(preload_data) != preload_bytes:
                    raise VpkError(f"Truncated VPK preload bytes for {stem!r}")

                if archive_index == VPK_EMBEDDED_ARCHIVE_INDEX:
                    if entry_offset + entry_length > header.file_data_section_size:
                        raise VpkError(
                            f"VPK entry {_join_vpk_path(ext, directory, stem)!r} "
                            f"exceeds file data section bounds"
                        )

                entries.append(
                    VpkEntry(
                        path=_join_vpk_path(ext, directory, stem),
                        crc=crc,
                        preload_bytes=preload_bytes,
                        archive_index=archive_index,
                        entry_offset=entry_offset,
                        entry_length=entry_length,
                        terminator=terminator,
                        preload_data=preload_data,
                    )
                )

    if stream.tell() != header.tree_size:
        raise VpkError(
            f"VPK directory tree size mismatch: parsed {stream.tell()} bytes, "
            f"header declares {header.tree_size}"
        )

    return header, entries


def _read_entry_payload(
    fp: BinaryIO,
    data_section_start: int,
    entry: VpkEntry,
    *,
    verify_crc: bool,
) -> bytes:
    """Read an embedded VPK entry's bytes and optionally verify its IEEE CRC32."""
    if entry.archive_index != VPK_EMBEDDED_ARCHIVE_INDEX:
        raise VpkError(
            f"Entry {entry.path!r} references external archive index {entry.archive_index}; "
            "only single-file VPK archives (0x7fff) are supported"
        )
    fp.seek(data_section_start + entry.entry_offset)
    body = fp.read(entry.entry_length)
    if len(body) != entry.entry_length:
        raise VpkError(f"Truncated payload for VPK entry {entry.path!r}")
    payload = entry.preload_data + body
    if verify_crc:
        actual_crc = zlib.crc32(payload) & 0xFFFFFFFF
        if actual_crc != entry.crc:
            raise VpkError(
                f"CRC32 mismatch for {entry.path!r}: "
                f"expected 0x{entry.crc:08x}, got 0x{actual_crc:08x}"
            )
    return payload


def verify_vpk(vpk_path: Path | str) -> list[VpkEntry]:
    """Verify VPK v2 header, directory tree, and CRC32 checksums of all entries."""
    path = Path(vpk_path)
    header, entries = read_vpk_entries(path)
    data_section_start = VPK_HEADER_SIZE + header.tree_size

    with path.open("rb") as fp:
        for entry in entries:
            _read_entry_payload(fp, data_section_start, entry, verify_crc=True)

    return entries


def list_vpk(vpk_path: Path | str, *, verify_crc: bool = False) -> list[str]:
    """Return the sorted list of POSIX relative file paths stored in ``vpk_path``."""
    entries = verify_vpk(vpk_path) if verify_crc else read_vpk_entries(vpk_path)[1]
    return sorted(entry.path for entry in entries)


def extract_vpk(
    vpk_path: Path | str,
    output_dir: Path | str,
    *,
    verify_crc: bool = True,
) -> list[Path]:
    """Extract all files from ``vpk_path`` into ``output_dir``, verifying CRC32 by default."""
    path = Path(vpk_path)
    dest_root = Path(output_dir)
    dest_root.mkdir(parents=True, exist_ok=True)
    resolved_root = dest_root.resolve()

    header, entries = read_vpk_entries(path)
    data_section_start = VPK_HEADER_SIZE + header.tree_size
    extracted: list[Path] = []

    with path.open("rb") as fp:
        for entry in entries:
            safe_rel = _validate_safe_relative_path(entry.path)
            target = (dest_root / Path(*safe_rel.parts)).resolve()
            try:
                target.relative_to(resolved_root)
            except ValueError as exc:
                raise VpkError(f"Path traversal blocked for {entry.path!r}") from exc

            payload = _read_entry_payload(
                fp, data_section_start, entry, verify_crc=verify_crc
            )
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(payload)
            extracted.append(target)

    return extracted


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Pack a directory into a deterministic single-file VPK v2 archive, "
            "or inspect/verify/extract an existing VPK archive."
        ),
    )
    parser.add_argument(
        "source_dir",
        nargs="?",
        type=Path,
        help="Directory to pack into a VPK archive.",
    )
    parser.add_argument(
        "output_vpk",
        nargs="?",
        type=Path,
        help="Destination .vpk file path when packing.",
    )
    parser.add_argument(
        "--list",
        dest="list_path",
        type=Path,
        metavar="VPK_PATH",
        help="List all file paths stored in the given VPK archive.",
    )
    parser.add_argument(
        "--verify",
        dest="verify_path",
        type=Path,
        metavar="VPK_PATH",
        help="Verify header, directory tree, and CRC32 checksums of the given VPK archive.",
    )
    parser.add_argument(
        "--extract",
        dest="extract_path",
        type=Path,
        metavar="VPK_PATH",
        help="Extract all files from the given VPK archive into --output.",
    )
    parser.add_argument(
        "-o",
        "--output",
        dest="output_flag",
        type=Path,
        metavar="PATH",
        help="Output .vpk path (when packing) or destination directory (with --extract).",
    )
    parser.add_argument(
        "--verbose",
        action="store_true",
        help="Include file sizes and CRC32 checksums when listing entries.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    modes_selected = sum(
        bool(x) for x in (args.list_path, args.verify_path, args.extract_path)
    )
    if modes_selected > 1:
        parser.error("Specify only one of --list, --verify, or --extract.")

    try:
        if args.list_path is not None:
            _, entries = read_vpk_entries(args.list_path)
            for entry in sorted(entries, key=lambda e: e.path):
                if args.verbose:
                    print(f"{entry.path}\t{entry.entry_length} bytes\tcrc32=0x{entry.crc:08x}")
                else:
                    print(entry.path)
            return 0

        if args.verify_path is not None:
            entries = verify_vpk(args.verify_path)
            print(f"OK: {args.verify_path} ({len(entries)} entries verified)")
            return 0

        if args.extract_path is not None:
            dest_dir = args.output_flag or args.source_dir
            if dest_dir is None:
                parser.error("--extract requires --output <dest_dir>.")
            extracted = extract_vpk(args.extract_path, dest_dir, verify_crc=True)
            print(f"Extracted {len(extracted)} files to {dest_dir}")
            return 0

        if args.source_dir is None:
            parser.error(
                "Provide <source_dir> <output_vpk> to pack, or use --list/--verify/--extract."
            )
        output_vpk = args.output_vpk or args.output_flag
        if output_vpk is None:
            parser.error("Provide <output_vpk> (or --output <output_vpk>) when packing.")

        entries = pack_directory(args.source_dir, output_vpk)
        print(f"Packed {len(entries)} files into {output_vpk}")
        return 0
    except (OSError, VpkError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1


if __name__ == "__main__":
    raise SystemExit(main())
