"""Fermeture d'une application au repos, sur horloge et connexions simulées."""
import json
from pathlib import Path
import tempfile
import threading
from types import SimpleNamespace
import unittest
from unittest.mock import Mock, call, patch

from test_native_installers import u


class UpdateExitTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root))
        self.enterContext(patch.dict(u.os.environ, RUSTPILOT_CLOSED_ONLY="0"))
        self.run = self.enterContext(patch.object(u, "run", side_effect=AssertionError("Commande imprévue")))
        self.info = dict(running=True, online=True, pid=42)
        self.status = self.enterContext(patch.object(u, "status", return_value=self.info))
        self.now = 1000
        self.enterContext(patch.object(u, "time", SimpleNamespace(
            time=lambda: self.now, monotonic=lambda: self.now)))
        self.cancel = threading.Event()
        self.enterContext(patch.object(self.cancel, "wait", side_effect=self.advance))
        self.report = Mock()

    def advance(self, seconds):
        self.now += seconds
        self.assertLess(self.now, 1100, "Boucle d’attente sans fin")
        return self.cancel.is_set()

    def wait(self, key, **initial):
        plan = dict(app=key, running=True, close_pid=42)
        plan.update(initial)
        return u.wait_for_exit(plan, self.report, self.cancel, batch=False)

    def test_only_verified_process_ids_are_eligible(self):
        for pid in (None, True, 0, -1, "42", 2**32):
            with self.subTest(pid=pid):
                self.assertEqual(u.close_pid("luma", dict(self.info, pid=pid)), 0)
        self.assertEqual(u.close_pid("luma", dict(self.info, instance={"pid": 43})), 43)
        self.assertEqual(u.close_pid("rustsynapse", dict(self.info, main_running=False)), 0)
        self.assertEqual(u.close_pid("rustify", self.info), 0)
        self.assertEqual(u.close_pid("dorion", self.info), 0)

    def test_batch_natural_exit_is_preserved_through_plan_refresh_and_session_change(self):
        for key in u.APPS:
            with self.subTest(key=key):
                intent = dict(app=key, job="1" * 32, commit="3" * 40, sha256="d" * 64,
                              before="a" * 64, setup_sha256="", close_pid="0")
                current = dict(intent, running=True, close_pid=42, current=False, pending=False)
                with patch.object(u, "fetch", return_value=current), patch.object(u, "request_exit") as close:
                    plan = u.confirmed_batch(intent)
                    self.assertEqual(plan["close_pid"], 0)
                    self.status.side_effect = [self.info, dict(self.info, pid=456), dict(running=False)]
                    self.assertFalse(u.wait_for_exit(plan, self.report, self.cancel, True))
                    close.assert_not_called()

    def test_rustrecord_never_requests_exit_or_reopens_even_with_a_supplied_pid(self):
        self.assertEqual(u.close_pid("rustrecord", self.info), 0)
        self.assertFalse(u.request_exit("rustrecord", self.info, self.cancel))
        self.status.side_effect = [self.info, dict(self.info, online=False), {"running": False}]
        with patch.object(u, "request_exit") as close:
            self.assertFalse(self.wait("rustrecord", close_pid=42))
            close.assert_not_called()
        self.assertIn("Quitter dans RustRecord", self.report.call_args.args[1])
        self.run.assert_not_called()
        self.assertFalse(list(self.root.rglob("close-*")))

    def test_refused_or_unknown_activity_never_sends_quit(self):
        mixer = dict(running=False, dirty=False, audio_pending=False)
        player = dict(busy=False, editing=False, loading=False)
        steam = dict(busy=False, playing=False, launching=False, has_transfers=False, active_downloads=0)
        devices = dict(waiting=False, dirty=False, dialog=False, analog_active=False,
                       measuring=False, streaming=False, indicator=False)
        for key, state, extra in [
            ("rustmeeter", dict(mixer, running=True), {}),
            ("rustmeeter", dict(mixer, dirty=True), {}),
            ("rustmeeter", dict(mixer, audio_pending=True), {}),
            ("rustmeeter", dict(mixer, autosave_error="échec"), {}),
            ("rustmeeter", {}, {}),
            ("luma", dict(player, playing=True), {}),
            ("luma", dict(player, transfers=[{}]), {}),
            ("luma", dict(player, editing=True), {}),
            ("luma", {}, {}),
            ("aurora", dict(steam, playing=True), {}),
            ("aurora", steam, {"moving": [{}]}),
            ("rustsynapse", devices, {"online": True}),
            ("rustsynapse", dict(devices, measuring=True), {"online": False}),
            ("rustsynapse", dict(devices, dirty=True), {"online": False}),
            ("sillage", {"tabs": 5}, [{"id": 1, "count": 5}]),
        ]:
            with self.subTest(key=key, state=state), patch.object(u, "call_pilot", side_effect=[state, extra]) as api:
                self.assertFalse(u.request_exit(key, self.info, self.cancel))
                for invocation in api.call_args_list:
                    self.assertIn(invocation.args[1], ("state", "downloads.list", "preview.status", "windows.list"))

    def test_rustflix_playback_keeps_the_session_busy_while_browsing(self):
        for screen in ("library", "settings"):
            state = dict(screen=screen, busy=False, editing=False, loading=False, playing="Rivages")
            with self.subTest(screen=screen), patch.object(u, "call_pilot", return_value=state) as api:
                self.assertFalse(u.request_exit("luma", self.info, self.cancel))
                api.assert_called_once_with("luma", "state")
        self.run.assert_not_called()

    def test_quit_binds_the_final_ipc_request_to_the_original_pid(self):
        self.run.side_effect = [None, json.dumps(dict(running=False, dirty=False, audio_pending=False)), None, "{}"]
        self.assertTrue(u.request_exit("rustmeeter", self.info, self.cancel))
        self.run.assert_called_with(u.PILOT, "rustmeeter", "quit", "confirm=true",
                                    env={"RUSTPILOT_EXIT_PID": "42"})

    def test_session_replaced_during_state_read_is_spared(self):
        self.status.return_value = dict(self.info, pid=43)
        with patch.object(u, "call_pilot", return_value=dict(busy=False, editing=False, loading=False)) as api:
            self.assertFalse(u.request_exit("luma", self.info, self.cancel))
            api.assert_called_once_with("luma", "state")

    def test_cancel_during_final_check_prevents_quit(self):
        def delayed_status(key):
            self.cancel.set()
            return self.info

        self.status.side_effect = delayed_status
        with patch.object(u, "call_pilot", return_value=dict(busy=False, editing=False, loading=False)) as api:
            self.assertFalse(u.request_exit("luma", self.info, self.cancel))
            api.assert_called_once_with("luma", "state")

    def test_retry_after_playback_then_send_only_one_quit(self):
        self.status.side_effect = lambda _: self.info if self.now < 1030 else {"running": False}
        player = dict(busy=False, editing=False, loading=False)
        with patch.object(u, "call_pilot", side_effect=[dict(player, playing=True), player, {}]) as api:
            self.assertTrue(self.wait("luma"))
            self.assertEqual(api.call_args_list, [call("luma", "state"), call("luma", "state"),
                                                  call("luma", "app.quit", expected_pid=42)])

    def test_no_request_for_new_or_replaced_sessions_even_if_pid_reappears(self):
        with patch.object(u, "request_exit") as close:
            for initial in (dict(running=False), dict(close_pid=0), {}):
                with self.subTest(initial=initial):
                    first = self.info if initial else dict(self.info, pid=43)
                    self.status.side_effect = [first, self.info, {"running": False}]
                    self.assertFalse(self.wait("luma", **initial))
            close.assert_not_called()

    def test_closed_only_mode_rejects_late_start(self):
        with patch.dict(u.os.environ, RUSTPILOT_CLOSED_ONLY="1"), patch.object(u, "request_exit") as close:
            with self.assertRaisesRegex(RuntimeError, "Session ouverte"):
                self.wait("luma")
            close.assert_not_called()

    def test_refresh_marker_while_busy_then_remove_only_our_marker(self):
        path = self.root / "rustapps/close-42.json"
        path.parent.mkdir()
        other = path.with_name("close-43.json")
        other.write_bytes(b"other")
        self.status.side_effect = lambda _: self.info if self.now < 1042 else {"running": False}
        with patch.object(u, "save", wraps=u.save) as save:
            self.assertTrue(self.wait("rustapps"))
            self.assertEqual([c.args[1]["updated"] for c in save.call_args_list], [1000, 1020, 1040])
        self.assertFalse(path.exists())
        self.assertEqual(other.read_bytes(), b"other")

    def test_cancel_removes_marker_even_if_refresh_was_refused(self):
        path = self.root / "chroma/close-42.json"
        path.parent.mkdir()
        self.status.side_effect = lambda _: dict(self.info, online=self.now < 1020)

        def stop_after_refresh(*args):
            if self.now >= 1020:
                self.cancel.set()

        self.report.side_effect = stop_after_refresh
        with patch.object(u, "save", wraps=u.save) as save:
            self.assertFalse(self.wait("chroma"))
            save.assert_called_once()
        self.assertTrue(self.cancel.is_set())
        self.assertFalse(path.exists())

    def test_integrated_players_use_a_short_lived_close_request_and_reopen(self):
        for key in ("dorion", "rustify"):
            live = dict(self.info, main_running=True, instance={"pid":42})
            self.status.side_effect = [live, {"running":False}]
            path = self.root / key / "close-42.json"
            path.parent.mkdir()
            with patch.object(u, "save", wraps=u.save) as save:
                self.assertTrue(self.wait(key))
                save.assert_called_once_with(path, dict(app=key, pid=42, updated=self.now - 2))
            self.assertFalse(path.exists())

    def test_browser_reopens_after_user_confirms_exit_without_killing_tabs(self):
        self.status.side_effect = [self.info, {"running":False}]
        self.assertTrue(self.wait("sillage"))
        self.run.assert_not_called()

    def test_only_dorion_companion_after_client_exit_without_restart(self):
        path = self.root / "dorion/close-42.json"
        path.parent.mkdir()
        both = dict(self.info, main_running=True, pid=89, companion_running=True, companion_pid=42)
        self.status.side_effect = lambda _: (both if self.now < 1006 else
                                             dict(both, main_running=False) if self.now < 1008 else
                                             {"running": False})
        with patch.object(u, "save", wraps=u.save) as save:
            self.assertFalse(self.wait("dorion"))
            save.assert_called_once_with(path, dict(app="dorion", pid=42, updated=1006))
        self.assertFalse(path.exists())
        self.run.assert_not_called()


if __name__ == "__main__":
    unittest.main()
