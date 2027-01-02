"""Vérifications locales sur des reçus et des exécutables fictifs."""
import io
import json
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import Mock, patch

from test_native_installers import u


class ReconcileTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root))
        self.key = "rustsynapse"
        self.folder = self.root / self.key
        self.folder.mkdir()
        self.program = self.folder / "test.exe"
        self.program.write_bytes(b"fixture")
        self.intent = dict(app=self.key, version="1.2.3", job="a" * 32, commit="1" * 40, sha256="f" * 64)
        self.request = self.enterContext(patch.object(u, "request", side_effect=AssertionError("réseau inattendu")))
        self.enterContext(patch.object(u, "run", side_effect=AssertionError("programme inattendu")))
        self.enterContext(patch.object(u, "program_path", return_value=self.program))
        self.disk = self.enterContext(patch.object(u, "disk_version", return_value="1.2.3.0"))
        self.reg = self.enterContext(patch.object(u, "registration", return_value="1.2.3"))
        self.enterContext(patch.object(u, "occupied", return_value=True))
        self.enterContext(patch.object(u, "status", return_value=dict(running=True, instance=dict(version="1.2.2"))))
        self.batch = self.folder / "batch.json"
        u.save(self.batch, dict(self.intent, state="installing"))
        u.remember(dict(self.intent, published="2026-01-01T00:00:00Z"))

    def diagnose(self):
        return u.diagnose(self.key, json.dumps(self.intent))

    def test_confirm_disk_version_separately_from_live_session(self):
        result = self.diagnose()
        self.assertEqual(result["state"], "done")
        self.assertEqual(result["disk_version"], "1.2.3.0")
        self.assertEqual(result["active_version"], "1.2.2")
        self.assertTrue(result["blocked"])
        self.assertNotIn(str(self.root), json.dumps(result))
        self.assertEqual(sorted(p.name for p in self.folder.iterdir()), ["batch.json", "installed.json", "test.exe"])
        self.program.write_bytes(b"changed")
        self.assertEqual(self.diagnose()["state"], "manual")

    def test_never_replay_with_a_missing_or_mismatched_receipt(self):
        for field in ("job", "sha256", "commit"):
            u.save(self.batch, dict(self.intent, state="done", **{field: "other"}))
            self.assertEqual(self.diagnose()["state"], "manual")
        self.batch.unlink()
        self.assertEqual(self.diagnose()["state"], "manual")
        with self.assertRaises(RuntimeError):
            u.diagnose(self.key, json.dumps(dict(self.intent, path="bad")))

    def test_failed_download_can_be_reselected_but_uncertain_installation_cannot(self):
        self.disk.return_value = self.reg.return_value = "1.2.2"
        self.assertEqual(self.diagnose()["state"], "manual")
        u.save(self.batch, dict(self.intent, state="downloading"))
        with u.locked(self.key, "batch.lock"):
            self.assertEqual(self.diagnose()["state"], "unknown")
        self.assertEqual(self.diagnose()["state"], "error")

    def test_reboot_is_structured_in_batch(self):
        intent = dict(self.intent, setup_sha256="", before="d" * 64)
        del intent["version"]
        with patch.object(u, "apply", return_value=True):
            u.batch_update(self.key, json.dumps(intent))
        receipt = json.loads(self.batch.read_bytes())
        self.assertTrue(receipt["reboot_required"])
        self.assertEqual(receipt["state"], "reboot")
        self.assertEqual(self.diagnose()["state"], "reboot")

    def test_refuse_low_space_before_start(self):
        with patch.object(u.shutil, "disk_usage", return_value=Mock(free=1)), \
                self.assertRaisesRegex(RuntimeError, "Espace"):
            u.check_space(self.key, self.folder, 500)

    def test_wait_for_boot_and_hand_off_unverifiable_result_without_replay(self):
        (self.folder / "installed.json").unlink()
        with patch.object(u, "pending_boot", return_value=True):
            self.assertEqual(self.diagnose()["state"], "reboot")
        with patch.object(u, "pending_boot", return_value=False):
            result = self.diagnose()
            self.assertEqual(result["state"], "manual")
            self.assertFalse(result["verified"] or result.get("retryable"))

    def test_self_update_requires_trusted_copy_and_both_references_before_transfer(self):
        key = "rustapps"
        path = self.folder / "RustApps-1.3.0-x64.msi"
        plan = dict(self.intent, app=key, asset=path.name, version="1.3.0", size=1000, native=True,
                    tag="windows-" + self.intent["commit"])
        with patch.object(u, "FROZEN", True), patch.object(sys, "_MEIPASS", str(self.root), create=True), \
                patch.object(u, "trusted_self_worker", return_value=False) as trusted, \
                patch.object(u, "run", return_value="NotSigned"), patch.object(u, "verify_catalogue") as verify, \
                patch.object(u, "download") as download:
            with self.assertRaisesRegex(RuntimeError, "Copie"):
                u.native_update(plan, self.folder, Mock(), threading.Event(), True)
            verify.assert_not_called()
            trusted.return_value = True
            verify.side_effect = RuntimeError("private")
            with self.assertRaisesRegex(RuntimeError, "Autorisation"):
                u.native_update(plan, self.folder, Mock(), threading.Event(), True)
            self.request.assert_not_called()
            verify.side_effect = self.request.side_effect = None
            def response(data):
                reply = io.BytesIO(data)
                reply.status = 200
                reply.geturl = lambda: "https://raw.githubusercontent.com/devnsanchez/RustApps/main/docs/rustapps-msi-v1.txt"
                return reply
            self.request.return_value = response(b"wrong")
            with self.assertRaisesRegex(RuntimeError, "registre MSI"):
                u.native_update(plan, self.folder, Mock(), threading.Event(), True)
            download.assert_not_called()
            self.request.return_value = response(f"1.3.0 {plan['tag']} 1000 {plan['sha256']}\n".encode())
            u.check_offer_permission(plan, path)
