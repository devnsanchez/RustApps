"""Réparations simulées dans un dossier jetable. Aucun registre ou installateur réel."""
from dataclasses import replace
import json
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import Mock, patch

from test_native_installers import u


class RepairClientTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root / "cache"))
        self.enterContext(patch.object(u, "FROZEN", True))
        self.worker = self.root / "worker.exe"
        self.enterContext(patch.object(u, "installed_suite_worker", return_value=self.worker))
        self.enterContext(patch.object(sys, "executable", str(self.worker)))
        self.enterContext(patch.object(u, "request", side_effect=AssertionError("réseau inattendu")))
        self.enterContext(patch.object(u, "run", side_effect=AssertionError("commande inattendue")))
        self.enterContext(patch.object(u, "latest", return_value={}))
        self.guard = self.enterContext(patch.object(u, "repair_guard"))
        self.authorize = self.enterContext(patch.object(u, "check_offer_permission"))
        self.occupied = self.enterContext(patch.object(u, "occupied", return_value=False))
        self.status = self.enterContext(patch.object(u, "status", return_value={"running": False}))
        self.reg = self.enterContext(patch.object(u, "registration", return_value="1.2.3"))
        self.ify = self.enterContext(patch.object(u, "rustify_registration", return_value="1.2.3"))
        self.disk = self.enterContext(patch.object(u, "disk_version", return_value="1.2.3.0"))
        self.reader = self.enterContext(patch.object(u, "rustify_msi")).return_value
        self.reader.installed_version.return_value = "1.2.3"
        self.offer = self.enterContext(patch.object(u, "release"))
        self.enterContext(patch.dict(u.APPS, {
            key: replace(app, target=self.root / app.target.name) for key, app in u.APPS.items()
        }))
        self.choose("rustrecord")

    def choose(self, key):
        self.key = key
        pin = u.OFFICIAL_INSTALLERS[key]
        self.offer.return_value = dict(version="1.2.3", native=True, asset=pin.asset.replace(pin.version, "1.2.3"),
                                       commit="v1.2.3" if key in u.VERSION_TAGS else "1" * 40, sha256="d" * 64)
        self.program = u.APPS[key].target / u.APPS[key].exe
        self.program.parent.mkdir(exist_ok=True)
        self.files = u.components(key, self.program, "1.2.3")
        for name, file in self.files.items():
            file.parent.mkdir(exist_ok=True, parents=True)
            file.write_bytes(name.encode())

    def diagnostic(self):
        return u.diagnose(self.key, json.dumps({"app": self.key}))

    def intent(self, plan):
        return {k: plan[k] for k in ("app", "commit", "sha256", "repair_snapshot", "before")} | dict(
            job="3" * 32, close_pid="0", repair="1", setup_sha256="")

    def test_partial_record_and_ify_installations_can_be_diagnosed(self):
        for key in ("rustrecord", "rustify"):
            self.choose(key)
            self.assertEqual(self.diagnostic()["state"], "done")
            self.program.unlink()
            status = self.diagnostic()
            self.assertTrue(status["repairable"])
            self.assertIn("missing:program", status["issues"])
            plan = u.repair_plan(key)
            self.assertEqual(plan["before"], "0" * 64)
            self.assertFalse(plan["running"] or plan["close_pid"] or plan["install"] or plan["current"])
            self.assertEqual(plan["registered_version"], plan["version"])
            self.assertTrue(plan["repair"])
            intent = self.intent(plan)
            self.assertIsNone(u.confirmed_batch(u.batch_request(key, json.dumps(intent)))["before"])
            self.program.write_bytes(b"new")
            with self.assertRaises(RuntimeError):
                u.confirmed_batch(intent)
        self.ify.assert_called_with(self.program, inspect_missing=True)

    def test_only_exact_closed_healthy_msi_context_can_proceed(self):
        with self.assertRaises(RuntimeError):
            u.repair_plan(self.key)
        self.files["README.md"].unlink()
        plan = u.repair_plan(self.key)
        intent = self.intent(plan)
        for forbidden in ("rustapps", "chroma", "dorion", "rustmeeter", "sillage"):
            with self.assertRaises(RuntimeError):
                u.repair_plan(forbidden)
        for changes in (dict(repair_snapshot=""), dict(close_pid="5"), dict(repair="0")):
            with self.assertRaises(RuntimeError):
                u.batch_request(self.key, json.dumps(dict(intent, **changes)))
        for version in ("1.2.2", "1.2.4"):
            self.offer.return_value["version"] = version
            with self.assertRaises(RuntimeError):
                u.repair_plan(self.key)
        self.offer.return_value["version"] = "1.2.3"
        self.status.return_value = {"running": True}
        with self.assertRaises(RuntimeError):
            u.confirmed_batch(intent)
        self.status.return_value = {"running": False}
        self.occupied.return_value = None
        with self.assertRaises(RuntimeError):
            u.confirmed_batch(intent)
        self.occupied.return_value = False
        self.files["Notices.txt"].write_bytes(b"changed")
        with self.assertRaisesRegex(RuntimeError, "diagnostic"):
            u.confirmed_batch(intent)

    def test_never_replace_a_component_which_differs_from_the_receipt(self):
        (u.CACHE / self.key).mkdir(parents=True)
        u.remember(dict(self.offer.return_value, app=self.key, published="2026-01-01T00:00:00Z", job="3" * 32))
        self.files["README.md"].unlink()
        self.files["Notices.txt"].write_bytes(b"changed")
        status = self.diagnostic()
        self.assertIn("changed:Notices.txt", status["issues"])
        self.assertFalse(status["repairable"])
        with self.assertRaises(RuntimeError):
            u.repair_plan(self.key)

    def test_exact_product_and_defender_mandatory_at_last_moment(self):
        self.files["README.md"].unlink()
        plan = u.confirmed_batch(self.intent(u.repair_plan(self.key)))
        installer = self.root / plan["asset"]
        with patch.object(u, "same_msi_product", side_effect=RuntimeError("MSI")) as product, \
                patch.object(u, "verify_native_identity"), patch.object(u, "run") as run:
            with self.assertRaisesRegex(RuntimeError, "MSI"):
                u.launch_installer(plan, installer, "1.2.3")
            product.side_effect = None
            self.guard.side_effect = RuntimeError("Defender")
            with self.assertRaisesRegex(RuntimeError, "Defender"):
                u.launch_installer(plan, installer, "1.2.3")
            run.assert_not_called()
            self.guard.side_effect = None
            u.launch_installer(plan, installer, "1.2.3")
            run.assert_called_once()
            args = run.call_args.args
            self.assertIn("REINSTALL=ALL", args)
            self.assertIn("REINSTALLMODE=vp", args)
            self.assertIn("MSIRESTARTMANAGERCONTROL=Disable", args)
            self.assertIn("/norestart", args)

    def test_repair_never_requests_exit_and_never_reopens(self):
        self.files["README.md"].unlink()
        plan = u.confirmed_batch(self.intent(u.repair_plan(self.key)))
        with patch.object(u, "wait_for_exit") as wait, patch.object(u, "reopen") as reopen, \
                patch.object(u, "download"), patch.object(u, "check_space"), patch.object(u, "locked_installer"), \
                patch.object(u, "validate_installer"), patch.object(u, "install_native", return_value=False) as install:
            plan["size"] = 1
            self.status.return_value = {"running": True}
            with self.assertRaises(RuntimeError):
                u.native_update(plan, self.root, Mock(), threading.Event(), True)
            install.assert_not_called()
            self.status.return_value = {"running": False}
            u.native_update(plan, self.root, Mock(), threading.Event(), True)
            install.assert_called_once()
            wait.assert_not_called()
            reopen.assert_not_called()

    def test_proof_of_retained_previous_version_and_no_forced_downgrade(self):
        plan = dict(app=self.key, version="1.2.4", before=u.digest(self.program), disk_version="1.2.3.0")
        self.assertTrue(u.previous_confirmed(plan, "1.2.3"))
        with patch.object(u, "verify_suite_publisher", return_value="Valid"), \
                patch.object(u, "launch_installer", side_effect=u.InstallerError(self.key, 1603)) as launch, \
                self.assertRaisesRegex(RuntimeError, "version précédente 1.2.3"):
            u._install_native(plan, self.root / "fixture.msi", threading.Event(), None, None)
        launch.assert_called_once()
        self.files["Notices.txt"].unlink()
        self.assertFalse(u.previous_confirmed(plan, "1.2.3"))
