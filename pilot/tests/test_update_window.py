"""Vues et diagnostics de l’assistant sur données synthétiques, sans fenêtre Tk."""
from dataclasses import replace
import json
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater

ui = updater.local_tool("update_window")


class InstallerRecoveryTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(updater, "CACHE", self.root))
        (self.root / "rustsynapse").mkdir()
        self.package = self.root / "test.msi"
        self.package.write_bytes(b"installer")
        self.app = replace(updater.APPS["rustsynapse"], target=self.root)
        self.enterContext(patch.dict(updater.APPS, rustsynapse=self.app))
        self.program = self.root / self.app.exe
        self.plan = dict(app="rustsynapse", before=None, version="1.2.8",
                         sha256=updater.digest(self.package), published="", commit="f" * 40)
        self.status = self.enterContext(patch.object(updater, "status", return_value={"running": False}))
        self.enterContext(patch.object(updater, "registration", return_value="1.2.8"))
        self.enterContext(patch.object(updater, "disk_version", return_value="1.2.8"))
        # Le faux MSI n'est jamais exécuté. Le contrat de signature est testé séparément.
        self.publisher = self.enterContext(patch.object(updater, "verify_suite_publisher"))
        self.sleep = self.enterContext(patch.object(updater.time, "sleep"))
        self.process = self.enterContext(patch.object(updater.subprocess, "run"))

    def test_silent_error_or_private_output_for_every_product(self):
        for key, app in updater.APPS.items():
            for output in (b"", b"private installer output"):
                with self.subTest(key=key, output=output):
                    self.process.return_value = subprocess.CompletedProcess([], 1, output, output)
                    with self.assertRaises(updater.InstallerError) as err:
                        updater.run(self.package, installer=key)
                    note = ui.failure(err.exception).note
                    self.assertIn(app.title, note)
                    self.assertIn("code 1)", note)
                    self.assertNotIn("private", note)
                    self.assertNotIn(str(self.root), note)
                    self.assertFalse(note.endswith("—"))
                    self.assertLessEqual(len(note), 180)

    def test_reject_known_broken_rustcord_before_launch(self):
        sha = "85556fa147008310ed797da28c3f6d02810428e2b7886c11dab9767640adf79b"
        with self.assertRaisesRegex(RuntimeError, r"System\.dll.*7\.1\.7"):
            updater.validate_installer(dict(app="dorion", version="7.1.6", sha256=sha),
                                       self.root / "RustPilot-dorion-7.1.6-windows-x64-setup.exe")
        updater.check_installer_release("dorion", "7.1.7", "a" * 64)
        self.process.assert_not_called()

    def test_msi_busy_rechecks_publisher_before_retry(self):
        self.publisher.side_effect = [None, RuntimeError("signature")]
        self.process.return_value = subprocess.CompletedProcess([], 1618, b"", b"")
        with self.assertRaisesRegex(RuntimeError, "signature"):
            updater.install_native(self.plan, self.package)
        self.assertEqual(self.publisher.call_count, 2)
        self.assertEqual(self.process.call_count, 1)
        self.assertFalse(self.program.exists())

    def test_msi_busy_retries_and_checks_actual_installation(self):
        def finish(*args, **kwargs):
            if self.process.call_count == 1:
                return subprocess.CompletedProcess([], 1618, b"", b"")
            self.program.write_bytes(b"new")
            return subprocess.CompletedProcess([], 3010, b"", b"")
        self.process.side_effect = finish
        self.assertTrue(updater.install_native(self.plan, self.package))
        self.assertEqual(self.publisher.call_count, 2)
        self.sleep.assert_called_once_with(2)
        self.assertEqual(self.status.call_count, 2)
        receipt = json.loads((self.root / "rustsynapse/installed.json").read_bytes())
        self.assertEqual(receipt["sha256"], updater.digest(self.program))

    def test_no_retry_after_reopening_or_package_change(self):
        self.process.return_value = subprocess.CompletedProcess([], 1618, b"", b"")
        self.status.side_effect = [{"running": False}, {"running": True}, {"running": False}]
        with self.assertRaisesRegex(RuntimeError, "rouverte"):
            updater.install_native(self.plan, self.package)
        self.sleep.side_effect = lambda _: self.package.write_bytes(b"different")
        with self.assertRaisesRegex(RuntimeError, "modifié"):
            updater.install_native(self.plan, self.package)
        self.assertEqual(self.process.call_count, 2)
        self.assertFalse((self.root / "rustsynapse/installed.json").exists())

    def test_retry_refuses_registration_change(self):
        self.process.return_value = subprocess.CompletedProcess([], 1618, b"", b"")
        with patch.object(updater, "registration", side_effect=["1.2.6", None]), \
                self.assertRaisesRegex(RuntimeError, "inscription Windows"):
            updater.install_native(self.plan, self.package)
        self.process.assert_called_once()

    def test_bounded_retries_and_no_success_on_exit_code_alone(self):
        for code, attempts in ((1618, 4), (1603, 1), (3010, 1), (1, 1)):
            with self.subTest(code=code):
                self.process.reset_mock()
                self.process.return_value = subprocess.CompletedProcess([], code, b"", b"")
                with self.assertRaises(RuntimeError):
                    updater.install_native(self.plan, self.package)
                self.assertEqual(self.process.call_count, attempts)
                self.assertFalse((self.root / "rustsynapse/installed.json").exists())

    def test_exe_code_is_never_an_msi_retry_or_success(self):
        for code in (1, 32, 1618, 3010):
            self.process.reset_mock()
            self.process.return_value = subprocess.CompletedProcess([], code, b"", b"")
            app = replace(updater.APPS["dorion"], target=self.root)
            with patch.dict(updater.APPS, dorion=app), self.assertRaisesRegex(updater.InstallerError, f"code {code}"):
                updater.install_native(dict(self.plan, app="dorion"), self.root / "setup.exe")
            self.process.assert_called_once()
            self.sleep.assert_not_called()

    def test_batch_keeps_the_same_actionable_message(self):
        intent = dict(self.plan, job="1" * 32)
        error = updater.InstallerError("rustsynapse", 1618)
        with patch.object(updater, "batch_request", return_value=intent), patch.object(updater, "apply", side_effect=error):
            updater.batch_update("rustsynapse", "")
        record = json.loads((self.root / "rustsynapse/batch.json").read_bytes())
        self.assertEqual(record["state"], "error")
        self.assertEqual(record["message"], ui.failure(error).note)
        self.assertIn("1618", record["message"])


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
                          ("dorion", "RustCord"), ("rustify", "RustIfy"), ("rustrecord", "Quitter dans RustRecord")]:
            offer = ui.offer(dict(self.plan, app=key))
            self.assertIn(text, offer.note)
            self.assertNotIn("relance", offer.note)
        self.assertNotIn("relance", ui.offer(dict(self.plan, close_pid=0)).note)

    def test_only_real_transfers_have_a_percentage(self):
        self.assertIn("quittez RustMeeter", ui.offer(dict(self.plan, app="rustmeeter", close_pid=0)).note)
        for key in updater.ORIGINALS:
            self.assertNotIn("WinGet", ui.offer(dict(self.plan, app=key)).note)
        self.assertEqual(ui.step_view("Fin", "Redémarrez Windows", True).tone, "wait")
        self.assertFalse(ui.step_view("Redémarrage requis", "").can_cancel)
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
