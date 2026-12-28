"""Vues de l’assistant sur données synthétiques, sans créer de fenêtre Tk."""
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater

ui = updater.local_tool("update_window")


class UpdateWindowTests(unittest.TestCase):
    def setUp(self):
        self.plan = dict(app="luma", current=False, pending=False, version="0.5.1",
                         disk_version="0.5.0.0", size=12582912, running=True,
                         close_pid=12, commit="a" * 40)

    def test_exact_offer_and_same_version_revision(self):
        view = ui.offer(self.plan)
        self.assertEqual(view.action, "Mettre à jour")
        self.assertIn("au repos", view.note)
        self.assertEqual(ui.version_line(self.plan), "0.5.0  →  0.5.1  ·  12,0 Mo")
        self.assertEqual(ui.version_line(dict(self.plan, disk_version="0.5.1.0")),
                         "Version 0.5.1  ·  aaaaaaaa  ·  12,0 Mo")
        self.assertEqual(ui.offer(dict(self.plan, running=False)).note, "")
        self.assertEqual(ui.offer(dict(self.plan, install=True)).action, "Installer")
        self.assertIn("profils", ui.offer(dict(self.plan, migration=True)).note)

    def test_no_install_when_current_pending_or_unavailable(self):
        for variant in (dict(current=True), dict(pending=True)):
            self.assertFalse(ui.offer(dict(self.plan, **variant)).action)
        self.assertTrue(ui.offer(dict(self.plan, version=None)).retry)
        self.assertTrue(ui.failure(RuntimeError("Paquet incorrect.")).retry)
        self.assertNotIn("profil", ui.failure(RuntimeError(r"C:\profil\secret")).note)

    def test_protected_sessions_are_explicit(self):
        for key, text in [("rustmeeter", "mix"), ("sillage", "navigateur"),
                          ("dorion", "RustCord"), ("rustify", "RustIfy")]:
            offer = ui.offer(dict(self.plan, app=key))
            self.assertIn(text, offer.note)
            self.assertNotIn("relance", offer.note)
        self.assertNotIn("relance", ui.offer(dict(self.plan, close_pid=0)).note)

    def test_only_real_transfers_have_a_percentage(self):
        for n in (0, 3, 10):
            view = ui.step_view("Téléchargement", "", False, n, 10)
            self.assertEqual(view.progress, n * 10)
        for n, total in ((0, 0), (12, 10), (None, None), (-1, 10)):
            self.assertEqual(ui.step_view("Téléchargement", "100 %", False, n, total).progress, -1)
        waiting = ui.step_view("Installation à la fermeture", "Fermez l’aperçu.")
        self.assertIsNone(waiting.progress)
        self.assertTrue(waiting.can_cancel)
        for step in ("Installation", "Réouverture"):
            self.assertFalse(ui.step_view(step, "").can_cancel)
            self.assertEqual(ui.step_view(step, "").progress, -1)
        self.assertEqual(ui.step_view("Fin", "OK", True).tone, "success")
        self.assertEqual(ui.step_view("Fin", "Réouverture non confirmée.", True).tone, "wait")

    def test_assistant_uses_local_assets_and_does_not_auto_confirm(self):
        with patch.object(updater, "local_tool") as module, patch.object(updater, "apply") as install:
            for key, label in (("luma", "RustFlix"), ("rustmeeter", "RustMeeter"),
                               ("dorion", "RustCord")):
                updater.window(key, self.plan)
                name, icon, check, apply, initial = module.return_value.show.call_args.args
                self.assertEqual(name, label)
                self.assertEqual(icon.name, label.split(" · ")[0].lower() + ".png")
                self.assertIs(initial, self.plan)
                self.assertIs(apply, install)
                self.assertTrue(callable(check))
            install.assert_not_called()


if __name__ == "__main__":
    unittest.main()
