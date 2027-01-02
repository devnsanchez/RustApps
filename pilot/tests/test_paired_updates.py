"""Paquets simulés uniquement. Ne lance jamais WinGet."""
import unittest
from pathlib import Path
import threading
from unittest.mock import Mock, patch, call
from contextlib import nullcontext
from test_native_installers import u


class PairedTests(unittest.TestCase):
    def setUp(self):
        self.enterContext(patch.object(u, "locked", return_value=nullcontext()))
        self.cmd = self.enterContext(patch.object(u, "original_command"))
        self.busy = self.enterContext(patch.object(u, "original_busy", return_value=False))

    def test_only_three_fixed_destinations(self):
        self.assertEqual(set(u.ORIGINALS), {"dorion", "aurora", "rustify"})
        for key, package in (("dorion", "Discord.Discord"), ("aurora", "Valve.Steam"), ("rustify", "Spotify.Spotify")):
            self.cmd.reset_mock()
            self.cmd.side_effect = [True, True, True, True, False]
            self.assertEqual(u.update_original(key)["state"], "done")
            self.assertEqual(self.cmd.call_args_list[2], call("upgrade", package, "--silent"))
            self.assertEqual(self.cmd.call_args_list[-1], call("list", package, "--upgrade-available"))

    def test_never_install_missing_or_interrupt_active_programs(self):
        for state, seq in (("missing", [False]), ("current", [True,False]), ("busy", [True,True])):
            self.cmd.reset_mock()
            self.cmd.side_effect = seq
            self.busy.return_value = True
            self.assertEqual(u.update_original("dorion")["state"], state)
            self.assertTrue(all(c.args[0]=="list" for c in self.cmd.call_args_list))

    def test_no_false_success(self):
        for seq in ([True] * 5, [OSError()], [True, True, False]):
            self.cmd.side_effect = seq
            self.assertEqual(u.update_original("aurora")["state"], "error")

    def test_native_client_never_runs_winget_or_waits_for_an_unrelated_application(self):
        with patch.object(u, "check_offer_permission"), patch.object(u, "check_space"), \
                patch.object(u, "download"), patch.object(u, "locked_installer"), \
                patch.object(u, "validate_installer"), patch.object(u, "check_rustify_sums"), \
                patch.object(u, "wait_for_exit", return_value=True), \
                patch.object(u, "install_native", return_value=False), patch.object(u, "reopen") as reopen:
            for key in u.ORIGINALS:
                for batch in (False, True):
                    with self.subTest(key=key, batch=batch):
                        plan = dict(app=key, asset="fixture", sha256="1" * 64, running=True,
                                    size=1, version="1.2.3", install=False)
                        u.native_update(plan, Path("simulated"), Mock(), threading.Event(), batch)
                        reopen.assert_called_with(plan)
            self.assertEqual(reopen.call_count, 6)
            self.cmd.assert_not_called()
            self.busy.assert_not_called()
