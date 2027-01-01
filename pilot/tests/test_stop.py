"""Arrêt explicite depuis RustApps. Horloge, canaux et processus simulés."""
import io
import json
from pathlib import Path
import tempfile
import unittest
from unittest.mock import call, patch

from test_native_installers import u


class StopTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root))
        self.enterContext(patch.dict(u.os.environ))
        for key in [u.BATCH_ENV, "RUSTPILOT_UPDATE_STARTUP", "RUSTPILOT_CLOSED_ONLY"]:
            u.os.environ.pop(key, None)
        for name in ("run", "fetch", "apply", "window", "reopen", "batch_update"):
            self.enterContext(patch.object(u, name, side_effect=AssertionError(name)))
        self.live = dict(installed=True, running=True, main_running=True, online=True, pid=42)
        self.closed = dict(installed=True, running=False, main_running=False, online=False)
        self.status = self.enterContext(patch.object(u, "status", return_value=self.live))
        self.api = self.enterContext(patch.object(u, "call_pilot"))
        self.now = 1000
        self.enterContext(patch.object(u.time, "monotonic", side_effect=lambda: self.now))
        self.enterContext(patch.object(u.time, "sleep", side_effect=self.advance))

    def advance(self, seconds):
        self.now += seconds
        self.assertLess(self.now, 1020)

    def test_explicit_stop_uses_one_guarded_quit_and_verifies_exit(self):
        self.status.side_effect = [self.live, self.live, self.live, self.closed]
        self.api.side_effect = [dict(busy=False, editing=False, loading=False), {}]
        with patch.object(u.sys, "argv", ["worker", "luma", "--stop-confirmed", "42"]), \
                patch.object(u.sys, "stdout", io.StringIO()) as output:
            u.main()
            self.assertEqual(json.loads(output.getvalue()),
                             dict(app="luma", running=False, alreadyStopped=False))
        self.assertEqual(self.api.call_args_list, [call("luma", "state"),
                                                  call("luma", "app.quit", expected_pid=42)])

    def test_invalid_or_background_requests_do_not_read_any_session(self):
        for key, pid in (("rustrecord", 42), ("rustapps", 42), ("../luma", 42),
                         ("luma", True), ("luma", 0), ("luma", 2**32)):
            with self.subTest(key=key, pid=pid), self.assertRaises(RuntimeError):
                u.stop_session(key, pid)
        for name in [u.BATCH_ENV, "RUSTPILOT_UPDATE_STARTUP", "RUSTPILOT_CLOSED_ONLY"]:
            with patch.dict(u.os.environ, {name: "1"}), self.assertRaises(RuntimeError):
                u.stop_session("luma", 42)
        with u.locked("luma", "after-exit.lock"), self.assertRaises(u.Busy):
            u.stop_session("luma", 42)
        self.status.assert_not_called()
        self.api.assert_not_called()

    def test_no_signal_to_a_replacement_a_companion_or_an_already_closed_client(self):
        for info in (dict(self.live, pid=43), dict(self.live, installed=False),
                     dict(self.live, companion_running=True, companion_pid=42),
                     dict(self.live, main_running=False, companion_pid=42)):
            self.status.return_value = info
            with self.assertRaises(RuntimeError):
                u.stop_session("dorion", 42)
        self.status.return_value = self.closed
        self.assertTrue(u.stop_session("dorion", 42)["alreadyStopped"])
        self.api.assert_not_called()
        self.assertFalse(any(self.root.rglob("close-*.json")))

    def test_busy_client_is_never_retried_after_the_click(self):
        self.api.return_value = dict(running=True, dirty=False, audio_pending=False)
        with self.assertRaisesRegex(RuntimeError, "mix"):
            u.stop_session("rustmeeter", 42)
        self.api.assert_called_once_with("rustmeeter", "state")

    def test_slow_state_read_expires_without_sending_quit(self):
        def delayed(*_):
            self.advance(16)
            return dict(running=False, dirty=False, audio_pending=False)
        self.api.side_effect = delayed
        with self.assertRaisesRegex(RuntimeError, "expirée"):
            u.stop_session("rustmeeter", 42)
        self.api.assert_called_once_with("rustmeeter", "state")

    def test_marker_clients_remove_their_single_request_on_timeout_or_success(self):
        for key in ("dorion", "chroma", "rustify"):
            with self.subTest(key=key):
                marker = self.root / key / "close-42.json"
                live = dict(self.live, instance=dict(pid=42))
                self.now = 1000
                self.status.return_value = live
                with patch.object(u, "save", wraps=u.save) as save, self.assertRaisesRegex(
                        RuntimeError, "non confirmée"):
                    u.stop_session(key, 42)
                save.assert_called_once()
                self.assertEqual(save.call_args.args[0], marker)
                self.assertFalse(marker.exists())
                self.status.side_effect = [live, self.closed]
                self.assertFalse(u.stop_session(key, 42)["running"])
                self.assertFalse(marker.exists())
                self.status.side_effect = None

    def test_browser_counts_only_normal_tabs_and_rechecks_session(self):
        windows = [dict(id=1, count=2), dict(id=3, count=1)]
        for tabs, pid in [(2, 42), (3, 43)]:
            self.api.side_effect = [dict(tabs=tabs), windows]
            self.status.side_effect = [self.live, dict(self.live, pid=pid)]
            with self.assertRaisesRegex(RuntimeError, "changé"):
                u.stop_session("sillage", 42)
            self.assertEqual(self.api.call_args_list, [call("sillage", "state"),
                                                       call("sillage", "windows.list")])
            self.api.reset_mock()
        self.api.side_effect = [dict(tabs=3), windows, {}]
        self.status.side_effect = [self.live, self.live, self.closed]
        self.assertFalse(u.stop_session("sillage", 42)["running"])
        self.api.assert_called_with("sillage", "app.quit", "tabs=3", "confirm=true", expected_pid=42)
