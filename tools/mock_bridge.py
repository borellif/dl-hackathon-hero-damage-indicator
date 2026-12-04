#!/usr/bin/env python3
"""Standalone localhost mock bridge server for Deadlock Panorama UI iteration.

Implements the exact zero-certificate ``Image.SetImage`` / ``ImageLoaded`` HTTP
protocol used between ``hdi-helper`` and the Panorama Spectator HUD mod:

- ``GET /slot/{0..11}`` (ignoring ``?t=...``): ``200 OK`` (1x1 PNG) when active,
  ``404 Not Found`` when inactive or out-of-range.
- ``GET /heartbeat?clock=...&slots=...&heroes=...&dead=...&t=...``: logs and
  records parsed fields, returning ``200 OK`` (1x1 PNG).

Strictly binds to ``127.0.0.1`` only (rejects any non-loopback host).
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass, field
from http import HTTPStatus
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import logging
import re
import socket
import struct
import sys
import threading
import time
from typing import Iterable, TextIO
from urllib.parse import parse_qs, urlsplit
import zlib

DEFAULT_HOST = "127.0.0.1"
DEFAULT_PORT = 18791
DEFAULT_ROTATE_INTERVAL = 1.5
MIN_SLOT = 0
MAX_SLOT = 11
ALL_SLOTS: tuple[int, ...] = tuple(range(MIN_SLOT, MAX_SLOT + 1))

# Deterministic rotating patterns covering single-slot, teamfight multi-slot,
# all-12, and clear-all (fade-out check) states.
ROTATE_PATTERNS: tuple[tuple[int, ...], ...] = (
    (0,),
    (1,),
    (2,),
    (6,),
    (7,),
    (8,),
    (0, 1, 2),
    (6, 7, 8),
    (0, 3, 6, 9),
    (0, 1, 2, 6, 7, 8),
    ALL_SLOTS,
    (),
)

_SLOT_PATH_RE = re.compile(r"^/slot/([^/]+)$")
_CANONICAL_UINT_RE = re.compile(r"^(0|[1-9][0-9]*)$")


def _png_chunk(chunk_type: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(chunk_type + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + chunk_type + data + struct.pack(">I", crc)


def _build_1x1_transparent_png() -> bytes:
    """Construct a minimal valid 1x1 RGBA transparent PNG image."""
    signature = b"\x89PNG\r\n\x1a\n"
    ihdr = _png_chunk(b"IHDR", struct.pack(">IIBBBBB", 1, 1, 8, 6, 0, 0, 0))
    # Scanline: filter byte 0 + 1 RGBA pixel (0, 0, 0, 0).
    idat = _png_chunk(b"IDAT", zlib.compress(b"\x00\x00\x00\x00\x00"))
    iend = _png_chunk(b"IEND", b"")
    return signature + ihdr + idat + iend


PNG_1X1_BYTES: bytes = _build_1x1_transparent_png()


def validate_loopback_host(host: str) -> str:
    """Validate that ``host`` is strictly the IPv4 loopback address ``127.0.0.1``."""
    normalized = host.strip()
    if normalized != DEFAULT_HOST:
        raise ValueError(
            f"Refusing to bind mock_bridge to non-loopback host {host!r}; "
            f"only {DEFAULT_HOST!r} is permitted."
        )
    return normalized


def parse_slot_index(raw_slot: str) -> int | None:
    """Parse a canonical slot number in ``0..11``; return None if invalid or out of range."""
    if not _CANONICAL_UINT_RE.match(raw_slot):
        return None
    value = int(raw_slot)
    if MIN_SLOT <= value <= MAX_SLOT:
        return value
    return None


def _parse_optional_int(raw: str | None) -> int | None:
    if raw is None or raw.strip() == "":
        return None
    try:
        return int(raw.strip())
    except ValueError:
        return None


@dataclass(frozen=True)
class HeartbeatRecord:
    """Parsed payload received from Panorama's ``GET /heartbeat`` uplink."""

    clock: str
    slots: int | None
    heroes: tuple[str, ...]
    dead: int
    t: str
    received_at: float = field(default_factory=time.time)


class MockBridgeState:
    """Thread-safe active-slot state and recorded heartbeat history."""

    def __init__(self, initial_slots: Iterable[int] = ()) -> None:
        self._lock = threading.Lock()
        self._active_slots: set[int] = set()
        self._heartbeats: list[HeartbeatRecord] = []
        self.set_active_slots(initial_slots)

    def _validate_slot(self, slot: int) -> int:
        if not isinstance(slot, int) or isinstance(slot, bool) or not (MIN_SLOT <= slot <= MAX_SLOT):
            raise ValueError(f"Slot index must be an integer in {MIN_SLOT}..{MAX_SLOT}, got {slot!r}")
        return slot

    def set_active_slots(self, slots: Iterable[int]) -> set[int]:
        validated = {self._validate_slot(s) for s in slots}
        with self._lock:
            self._active_slots = validated
            return set(self._active_slots)

    def toggle_slot(self, slot: int) -> bool:
        idx = self._validate_slot(slot)
        with self._lock:
            if idx in self._active_slots:
                self._active_slots.remove(idx)
                return False
            self._active_slots.add(idx)
            return True

    def enable_slots(self, slots: Iterable[int]) -> set[int]:
        validated = {self._validate_slot(s) for s in slots}
        with self._lock:
            self._active_slots.update(validated)
            return set(self._active_slots)

    def disable_slots(self, slots: Iterable[int]) -> set[int]:
        validated = {self._validate_slot(s) for s in slots}
        with self._lock:
            self._active_slots.difference_update(validated)
            return set(self._active_slots)

    def enable_all(self) -> set[int]:
        return self.set_active_slots(ALL_SLOTS)

    def clear_all(self) -> set[int]:
        return self.set_active_slots(())

    def is_slot_active(self, slot: int) -> bool:
        with self._lock:
            return slot in self._active_slots

    def get_active_slots(self) -> list[int]:
        with self._lock:
            return sorted(self._active_slots)

    def record_heartbeat(self, record: HeartbeatRecord) -> None:
        with self._lock:
            self._heartbeats.append(record)

    @property
    def last_heartbeat(self) -> HeartbeatRecord | None:
        with self._lock:
            return self._heartbeats[-1] if self._heartbeats else None

    @property
    def heartbeats(self) -> list[HeartbeatRecord]:
        with self._lock:
            return list(self._heartbeats)


def parse_heartbeat_query(query: str) -> HeartbeatRecord:
    """Parse ``clock``, ``slots``, ``heroes``, ``dead``, and ``t`` from a URL query string."""
    params = parse_qs(query, keep_blank_values=True)
    clock = params.get("clock", [""])[0]
    slots = _parse_optional_int(params.get("slots", [None])[0])
    raw_heroes = params.get("heroes", [""])[0]
    heroes = tuple(name.strip() for name in raw_heroes.split(",") if name.strip())
    dead_parsed = _parse_optional_int(params.get("dead", ["0"])[0])
    dead = dead_parsed if dead_parsed is not None else 0
    t_val = params.get("t", [""])[0]
    return HeartbeatRecord(
        clock=clock,
        slots=slots,
        heroes=heroes,
        dead=dead,
        t=t_val,
    )


class _MockBridgeRequestHandler(BaseHTTPRequestHandler):
    """HTTP request handler serving ``/slot/{0..11}`` and ``/heartbeat``."""

    protocol_version = "HTTP/1.1"
    server: MockBridgeServer

    def _send_png(self) -> None:
        body = PNG_1X1_BYTES
        self.send_response(HTTPStatus.OK)
        self.send_header("Content-Type", "image/png")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def _send_not_found(self, message: str = "Not Found") -> None:
        body = message.encode("utf-8")
        self.send_response(HTTPStatus.NOT_FOUND)
        self.send_header("Content-Type", "text/plain; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "no-store")
        self.send_header("Connection", "close")
        self.end_headers()
        self.wfile.write(body)

    def do_GET(self) -> None:  # noqa: N802 - BaseHTTPRequestHandler naming
        parsed = urlsplit(self.path)
        route = parsed.path

        if route == "/heartbeat":
            record = parse_heartbeat_query(parsed.query)
            self.server.state.record_heartbeat(record)
            self.server.logger.info(
                "heartbeat clock=%s slots=%s dead=%d t=%s heroes=%s",
                record.clock,
                record.slots,
                record.dead,
                record.t,
                ",".join(record.heroes),
            )
            self._send_png()
            return

        slot_match = _SLOT_PATH_RE.match(route)
        if slot_match is not None:
            slot_idx = parse_slot_index(slot_match.group(1))
            if slot_idx is None:
                self._send_not_found("Invalid slot index")
                return
            if self.server.state.is_slot_active(slot_idx):
                self._send_png()
            else:
                self._send_not_found(f"Slot {slot_idx} inactive")
            return

        self._send_not_found()

    def log_message(self, format: str, *args: object) -> None:
        self.server.logger.debug("http %s - " + format, self.address_string(), *args)


class MockBridgeServer(ThreadingHTTPServer):
    """Importable loopback-only HTTP server for Deadlock Panorama bridge mocking."""

    address_family = socket.AF_INET
    allow_reuse_address = True
    daemon_threads = True

    def __init__(
        self,
        host: str = DEFAULT_HOST,
        port: int = DEFAULT_PORT,
        *,
        state: MockBridgeState | None = None,
        logger: logging.Logger | None = None,
    ) -> None:
        validated_host = validate_loopback_host(host)
        if not isinstance(port, int) or isinstance(port, bool) or not (0 <= port <= 65535):
            raise ValueError(f"Port must be an integer in 0..65535, got {port!r}")
        self.state = state if state is not None else MockBridgeState()
        self.logger = logger if logger is not None else logging.getLogger("hdi.mock_bridge")
        self._thread: threading.Thread | None = None
        super().__init__((validated_host, port), _MockBridgeRequestHandler)

    @property
    def base_url(self) -> str:
        host, port = self.server_address[:2]
        return f"http://{host}:{port}"

    def start_in_thread(self) -> threading.Thread:
        """Start ``serve_forever`` in a background daemon thread."""
        if self._thread is not None and self._thread.is_alive():
            return self._thread
        self._thread = threading.Thread(
            target=self.serve_forever,
            kwargs={"poll_interval": 0.05},
            name="hdi-mock-bridge",
            daemon=True,
        )
        self._thread.start()
        return self._thread

    def stop(self) -> None:
        """Shut down the HTTP server thread and close the listening socket."""
        self.shutdown()
        if self._thread is not None:
            self._thread.join(timeout=5.0)
            self._thread = None
        self.server_close()


def apply_interactive_command(state: MockBridgeState, raw_line: str) -> tuple[str, bool]:
    """Apply one interactive stdin command to ``state``.

    Returns ``(response_text, should_exit)``.
    """
    tokens = raw_line.strip().split()
    if not tokens:
        return "", False

    cmd = tokens[0].lower()
    if cmd in ("quit", "exit", "q"):
        return "Stopping mock bridge.", True

    if cmd in ("help", "?"):
        return (
            "Commands: <0..11> (toggle slot), all, clear, on <slots...>, "
            "off <slots...>, set <slots...>, status, quit",
            False,
        )

    if cmd == "all":
        active = sorted(state.enable_all())
        return f"Active slots: {active}", False

    if cmd in ("clear", "none"):
        state.clear_all()
        return "Active slots: []", False

    if cmd == "status":
        hb = state.last_heartbeat
        hb_str = (
            f"clock={hb.clock} slots={hb.slots} dead={hb.dead} heroes={list(hb.heroes)}"
            if hb is not None
            else "none"
        )
        return f"Active slots: {state.get_active_slots()} | Last heartbeat: {hb_str}", False

    if cmd in ("on", "off", "set"):
        parsed_slots: list[int] = []
        for tok in tokens[1:]:
            idx = parse_slot_index(tok)
            if idx is None:
                return f"Invalid slot {tok!r} (expected 0..11).", False
            parsed_slots.append(idx)
        if cmd == "on":
            state.enable_slots(parsed_slots)
        elif cmd == "off":
            state.disable_slots(parsed_slots)
        else:
            state.set_active_slots(parsed_slots)
        return f"Active slots: {state.get_active_slots()}", False

    # Allow bare slot numbers like "0" or "0 3 7" to toggle each listed slot.
    toggled: list[int] = []
    for tok in tokens:
        idx = parse_slot_index(tok)
        if idx is None:
            return f"Unknown command or invalid slot: {raw_line.strip()!r} (type 'help')", False
        toggled.append(idx)
    for idx in toggled:
        state.toggle_slot(idx)
    return f"Active slots: {state.get_active_slots()}", False


def run_rotate_loop(
    state: MockBridgeState,
    stop_event: threading.Event,
    *,
    interval: float = DEFAULT_ROTATE_INTERVAL,
    patterns: tuple[tuple[int, ...], ...] = ROTATE_PATTERNS,
    logger: logging.Logger | None = None,
) -> None:
    """Deterministically cycle active slot patterns until ``stop_event`` is set."""
    log = logger or logging.getLogger("hdi.mock_bridge")
    idx = 0
    while not stop_event.is_set():
        pattern = patterns[idx % len(patterns)]
        state.set_active_slots(pattern)
        log.info("rotate step=%d active_slots=%s", idx, list(pattern))
        idx += 1
        if stop_event.wait(interval):
            break


def run_interactive_loop(
    state: MockBridgeState,
    *,
    input_stream: TextIO = sys.stdin,
    output_stream: TextIO = sys.stdout,
) -> None:
    """Read slot-toggle commands from ``input_stream`` until EOF or ``quit``."""
    print(
        "Interactive mode ready. Type slot numbers (0..11), 'all', 'clear', "
        "'set 0 1 2', 'status', 'help', or 'quit'.",
        file=output_stream,
        flush=True,
    )
    for raw_line in input_stream:
        reply, should_exit = apply_interactive_command(state, raw_line)
        if reply:
            print(reply, file=output_stream, flush=True)
        if should_exit:
            break


def _loopback_host_arg(value: str) -> str:
    try:
        return validate_loopback_host(value)
    except ValueError as exc:
        raise argparse.ArgumentTypeError(str(exc)) from exc


def build_arg_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(
        description=(
            "Run a localhost-only (127.0.0.1) mock bridge server for testing "
            "Deadlock Panorama Portrait Highlights without running hdi-helper."
        ),
    )
    parser.add_argument(
        "--host",
        type=_loopback_host_arg,
        default=DEFAULT_HOST,
        help="Bind host (strictly limited to 127.0.0.1).",
    )
    parser.add_argument(
        "--port",
        type=int,
        default=DEFAULT_PORT,
        help=f"Localhost TCP port to listen on (default: {DEFAULT_PORT}).",
    )
    parser.add_argument(
        "--mode",
        choices=("rotate", "interactive"),
        default="rotate",
        help=(
            "Slot activation mode: 'rotate' cycles single and multi-slot patterns; "
            "'interactive' reads toggle commands from stdin (default: rotate)."
        ),
    )
    parser.add_argument(
        "--interval",
        type=float,
        default=DEFAULT_ROTATE_INTERVAL,
        help=f"Seconds between steps in --mode rotate (default: {DEFAULT_ROTATE_INTERVAL}).",
    )
    parser.add_argument(
        "--quiet",
        action="store_true",
        help="Only log warnings and errors.",
    )
    return parser


def main(argv: list[str] | None = None) -> int:
    parser = build_arg_parser()
    args = parser.parse_args(argv)

    if args.interval <= 0:
        parser.error("--interval must be positive.")

    logging.basicConfig(
        level=logging.WARNING if args.quiet else logging.INFO,
        format="%(asctime)s [%(levelname)s] %(message)s",
    )
    logger = logging.getLogger("hdi.mock_bridge")

    try:
        server = MockBridgeServer(host=args.host, port=args.port, logger=logger)
    except (OSError, ValueError) as exc:
        print(f"Error: {exc}", file=sys.stderr)
        return 1

    stop_event = threading.Event()
    server.start_in_thread()
    logger.info("Mock bridge listening on %s (mode=%s)", server.base_url, args.mode)

    try:
        if args.mode == "rotate":
            run_rotate_loop(
                server.state,
                stop_event,
                interval=args.interval,
                logger=logger,
            )
        else:
            run_interactive_loop(server.state)
    except KeyboardInterrupt:
        logger.info("Interrupted; shutting down mock bridge.")
    finally:
        stop_event.set()
        server.stop()

    return 0


if __name__ == "__main__":
    raise SystemExit(main())
