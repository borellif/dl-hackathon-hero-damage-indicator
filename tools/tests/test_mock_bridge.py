"""Unit tests for tools/mock_bridge.py (localhost-only Panorama mock bridge)."""

from __future__ import annotations

import contextlib
import http.client
import io
import logging
import struct
import threading
import unittest

from tools import mock_bridge


class _ListLogHandler(logging.Handler):
    """Capture log records emitted by the mock bridge logger during tests."""

    def __init__(self) -> None:
        super().__init__()
        self.messages: list[str] = []

    def emit(self, record: logging.LogRecord) -> None:
        self.messages.append(self.format(record))


class TestMockBridge(unittest.TestCase):
    """Verify HTTP contract, heartbeat parsing, interactive/rotate modes, and loopback bind."""

    def setUp(self) -> None:
        self.logger = logging.getLogger(f"hdi.mock_bridge.test.{self.id()}")
        self.logger.setLevel(logging.DEBUG)
        self.logger.propagate = False
        self.log_handler = _ListLogHandler()
        self.logger.handlers = [self.log_handler]

        self.server = mock_bridge.MockBridgeServer(
            host="127.0.0.1",
            port=0,
            logger=self.logger,
        )
        self.server.start_in_thread()

    def tearDown(self) -> None:
        self.server.stop()
        self.logger.handlers.clear()

    def _get(self, path: str) -> tuple[int, dict[str, str], bytes]:
        host, port = self.server.server_address[:2]
        conn = http.client.HTTPConnection(host, port, timeout=5)
        try:
            conn.request("GET", path)
            resp = conn.getresponse()
            body = resp.read()
            headers = {k.lower(): v for k, v in resp.getheaders()}
            return resp.status, headers, body
        finally:
            conn.close()

    def test_active_slot_returns_200_valid_png(self) -> None:
        self.server.state.set_active_slots([0, 5, 11])

        for slot in (0, 5, 11):
            status, headers, body = self._get(f"/slot/{slot}?t=98765")
            self.assertEqual(status, 200)
            self.assertEqual(headers.get("content-type"), "image/png")
            self.assertTrue(body.startswith(b"\x89PNG\r\n\x1a\n"))
            # Verify IHDR specifies 1x1 dimensions and PNG terminates with IEND.
            ihdr_len = struct.unpack(">I", body[8:12])[0]
            self.assertEqual(body[12:16], b"IHDR")
            self.assertEqual(ihdr_len, 13)
            width, height = struct.unpack(">II", body[16:24])
            self.assertEqual((width, height), (1, 1))
            self.assertIn(b"IEND", body[-12:])

    def test_inactive_and_out_of_range_slots_return_404(self) -> None:
        self.server.state.set_active_slots([2])

        # Inactive valid slots return 404.
        for inactive_slot in (0, 1, 3, 11):
            status, _, _ = self._get(f"/slot/{inactive_slot}?t=1")
            self.assertEqual(status, 404)

        # Out-of-range and malformed slot paths return 404.
        for bad_path in ("/slot/12", "/slot/-1", "/slot/abc", "/slot/01", "/slot/", "/other"):
            status, _, _ = self._get(bad_path)
            self.assertEqual(status, 404, f"Expected 404 for {bad_path}")

    def test_heartbeat_records_clock_heroes_and_dead_mask(self) -> None:
        status, headers, body = self._get(
            "/heartbeat?clock=12:34&slots=12&heroes=Abrams,Bebop&dead=3&t=42"
        )
        self.assertEqual(status, 200)
        self.assertEqual(headers.get("content-type"), "image/png")
        self.assertTrue(body.startswith(b"\x89PNG\r\n\x1a\n"))

        record = self.server.state.last_heartbeat
        self.assertIsNotNone(record)
        assert record is not None
        self.assertEqual(record.clock, "12:34")
        self.assertEqual(record.slots, 12)
        self.assertEqual(record.heroes, ("Abrams", "Bebop"))
        self.assertEqual(record.dead, 3)
        self.assertEqual(record.t, "42")

        # Confirm heartbeat parameters were logged.
        combined_logs = "\n".join(self.log_handler.messages)
        self.assertIn("clock=12:34", combined_logs)
        self.assertIn("slots=12", combined_logs)
        self.assertIn("dead=3", combined_logs)
        self.assertIn("Abrams,Bebop", combined_logs)

    def test_loopback_bind_only(self) -> None:
        for bad_host in ("0.0.0.0", "192.168.1.10", "::", "localhost", "example.com", ""):
            with self.assertRaises(ValueError, msg=f"Should reject host {bad_host!r}"):
                mock_bridge.MockBridgeServer(host=bad_host, port=0)

            stderr = io.StringIO()
            with contextlib.redirect_stderr(stderr):
                with self.assertRaises(SystemExit) as ctx:
                    mock_bridge.build_arg_parser().parse_args(["--host", bad_host])
            self.assertNotEqual(ctx.exception.code, 0)

        # Valid loopback address binds cleanly on 127.0.0.1.
        self.assertEqual(self.server.server_address[0], "127.0.0.1")

    def test_interactive_commands_toggle_all_clear_and_status(self) -> None:
        state = mock_bridge.MockBridgeState()

        _, should_exit = mock_bridge.apply_interactive_command(state, "0")
        self.assertFalse(should_exit)
        self.assertEqual(state.get_active_slots(), [0])

        mock_bridge.apply_interactive_command(state, "0")
        self.assertEqual(state.get_active_slots(), [])

        mock_bridge.apply_interactive_command(state, "all")
        self.assertEqual(state.get_active_slots(), list(range(12)))

        mock_bridge.apply_interactive_command(state, "clear")
        self.assertEqual(state.get_active_slots(), [])

        mock_bridge.apply_interactive_command(state, "set 1 4 9")
        self.assertEqual(state.get_active_slots(), [1, 4, 9])

        status_reply, should_exit = mock_bridge.apply_interactive_command(state, "status")
        self.assertFalse(should_exit)
        self.assertIn("Active slots: [1, 4, 9]", status_reply)
        self.assertIn("Last heartbeat: none", status_reply)

        state.record_heartbeat(
            mock_bridge.HeartbeatRecord(
                clock="05:12",
                slots=12,
                heroes=("Abrams", "Haze"),
                dead=2,
                t="99",
            )
        )
        status_after_hb, should_exit = mock_bridge.apply_interactive_command(state, "status")
        self.assertFalse(should_exit)
        self.assertIn("Active slots: [1, 4, 9]", status_after_hb)
        self.assertIn("clock=05:12", status_after_hb)
        self.assertIn("slots=12", status_after_hb)
        self.assertIn("dead=2", status_after_hb)
        self.assertIn("['Abrams', 'Haze']", status_after_hb)

        _, should_exit = mock_bridge.apply_interactive_command(state, "quit")
        self.assertTrue(should_exit)

    def test_rotate_loop_cycles_single_and_multi_slot_patterns(self) -> None:
        # Confirm default rotation table includes both single-slot and multi-slot teamfight patterns.
        has_single = any(len(p) == 1 for p in mock_bridge.ROTATE_PATTERNS)
        has_multi = any(len(p) >= 3 for p in mock_bridge.ROTATE_PATTERNS)
        self.assertTrue(has_single)
        self.assertTrue(has_multi)
        for pattern in mock_bridge.ROTATE_PATTERNS:
            for slot in pattern:
                self.assertGreaterEqual(slot, 0)
                self.assertLessEqual(slot, 11)

        # Record every step transition across single-slot, multi-slot, empty, and wrap-around.
        stop_event = threading.Event()
        transitions: list[list[int]] = []

        class _RecordingState(mock_bridge.MockBridgeState):
            def set_active_slots(self, slots):
                active = super().set_active_slots(slots)
                if self._recording:
                    transitions.append(sorted(active))
                    if len(transitions) >= 4:
                        stop_event.set()
                return active

            def __init__(self) -> None:
                self._recording = False
                super().__init__()
                self._recording = True

        state = _RecordingState()
        mock_bridge.run_rotate_loop(
            state,
            stop_event,
            interval=0.001,
            patterns=((0,), (1, 2, 3), ()),
            logger=self.logger,
        )

        self.assertEqual(transitions, [[0], [1, 2, 3], [], [0]])
        combined_logs = "\n".join(self.log_handler.messages)
        self.assertIn("rotate step=0 active_slots=[0]", combined_logs)
        self.assertIn("rotate step=1 active_slots=[1, 2, 3]", combined_logs)
        self.assertIn("rotate step=2 active_slots=[]", combined_logs)
        self.assertIn("rotate step=3 active_slots=[0]", combined_logs)


if __name__ == "__main__":
    unittest.main()
