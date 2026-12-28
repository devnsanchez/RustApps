"""Paquets simulés uniquement. Ne lance jamais WinGet."""
import unittest
from unittest.mock import patch, call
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
