"""Mise à jour MSI locale sur sept fichiers factices, sans processus ni accès réseau."""
from dataclasses import replace
import hashlib
import json
from pathlib import Path
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import repair_rustapps as local
import rustify_msi as reader
import updater as u


class LocalUpdateTests(unittest.TestCase):
    def setUp(self):
        root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.dict(u.os.environ))
        for key in (u.BATCH_ENV, "RUSTPILOT_UPDATE_STARTUP", "RUSTAPPS_DATA", "RUSTPILOT_CLOSED_ONLY"):
            u.os.environ.pop(key, None)
        self.enterContext(patch.object(u, "CACHE", root / "cache"))
        base = root / "Programs/RustApps"
        self.enterContext(patch.dict(u.APPS, rustapps=replace(u.APPS["rustapps"], target=base)))
        (base / "RustPilot").mkdir(parents=True)
        self.files = {}
        for name in reader.rustapps_files("1.2.8").values():
            folder = base if name in ("RustApps.exe", "rustapps-cli.exe", "self-update.ps1") else base / "RustPilot"
            self.files[name] = folder / name
            self.files[name].write_bytes(b"old")
        self.path = root / "RustApps-1.2.10-x64.msi"
        self.path.write_bytes(b"MSI")
        self.sha = u.digest(self.path)
        self.arguments = [str(self.path), self.sha]
        self.state = dict(installed=True, running=False, online=True)
        self.enterContext(patch.object(u, "status", return_value=self.state))
        self.enterContext(patch.object(u, "rustify_msi", return_value=reader))
        self.installed = self.enterContext(patch.object(reader, "installed_version", return_value="1.2.8"))
        self.registered = self.enterContext(patch.object(u, "registration", return_value="1.2.8"))
        self.disk = self.enterContext(patch.object(u, "disk_version", return_value="1.2.8"))
        self.busy = self.enterContext(patch.object(u, "original_busy", return_value=False))
        self.enterContext(patch.object(u, "validate_installer"))
        self.metadata = self.enterContext(patch.object(u, "run", return_value="1.2.8.0\n1.2.8.0"))
        self.scan = self.enterContext(patch.object(u, "scan_rustapps", return_value=dict(
            Version="1.2.10", Defender="OK", Hashes={name: hashlib.sha256(b"new").hexdigest() for name in self.files})))
        self.after = self.enterContext(patch.object(u, "verify_installed_rustapps",
            side_effect=lambda plan, path, proof: u.match_rustapps_installation(proof)))
        self.install = self.enterContext(patch.object(u, "rustapps_msi", side_effect=self.simulate_msi))
        for action in ("reopen", "wait_for_exit", "request_exit", "latest", "request"):
            self.enterContext(patch.object(u, action, side_effect=AssertionError(action)))
        self.enterContext(patch.object(u.subprocess, "run", side_effect=AssertionError("Processus imprévu")))

    def simulate_msi(self, path, apply):
        self.assertEqual(path, self.path)
        self.assertTrue(apply)
        self.assertFalse(self.state["running"])
        self.assertEqual(u.os.environ["RUSTPILOT_CLOSED_ONLY"], "1")
        self.assertGreaterEqual(self.scan.call_count, 2)
        for file in self.files.values():
            file.write_bytes(b"new")
        self.installed.return_value = self.registered.return_value = self.disk.return_value = "1.2.10"
        self.metadata.return_value = "1.2.10.0\n1.2.10.0"

    def plan(self):
        return local.main(["--plan-update-msi", *self.arguments])

    def apply(self, token):
        return local.main(["--update-msi", *self.arguments, token])

    def test_running_plan_can_only_apply_after_natural_exit(self):
        self.state["running"] = True
        plan = self.plan()
        self.assertEqual((plan["action"], plan["operation"], plan["defender"]), ("updates.plan", "update", "OK"))
        self.assertEqual((plan["current"], plan["disk_version"], plan["version"]), ("1.2.8", "1.2.8", "1.2.10"))
        self.assertEqual(plan["before"], u.digest(self.files["RustApps.exe"]))
        self.assertTrue(plan["running"] and plan["closed_only"])
        self.assertFalse(plan["reopen"])
        with self.assertRaisesRegex(RuntimeError, "ouvert"):
            self.apply(plan["confirm"])
        self.state["running"] = False
        self.busy.return_value = True
        with self.assertRaisesRegex(RuntimeError, "CLI active"):
            self.apply(plan["confirm"])
        self.install.assert_not_called()
        self.busy.return_value = False
        result = self.apply(plan["confirm"])
        self.assertFalse(result["running"] or result["reboot_required"])
        self.install.assert_called_once_with(self.path, apply=True)
        self.assertEqual(self.scan.call_count, 2)
        self.after.assert_called_once()
        receipt = json.loads((u.CACHE / "rustapps/installed.json").read_bytes())
        self.assertEqual((receipt["source"], receipt["asset_sha256"], receipt["commit"]),
                         ("local-msi", self.sha, None))

    def test_changed_installation_or_approval_is_rejected(self):
        token = self.plan()["confirm"]
        with self.assertRaisesRegex(RuntimeError, "Confirmation"):
            self.apply("invalid")
        for file in self.files.values():
            with self.subTest(file=file.name), self.assertRaisesRegex(RuntimeError, "Confirmation"):
                file.write_bytes(b"other")
                self.apply(token)
            file.write_bytes(b"old")
        self.path.write_bytes(b"modified")
        with self.assertRaisesRegex(RuntimeError, "modifié"):
            self.apply(token)
        self.install.assert_not_called()

    def test_incomplete_inconsistent_or_newer_installation_rejected_before_scan(self):
        for mock in (self.registered, self.installed, self.disk, self.metadata):
            with self.subTest(mock=mock), patch.object(mock, "return_value", "1.2.9"), self.assertRaises(RuntimeError):
                self.plan()
        for version in ("1.2.10", "1.2.11"):
            self.installed.return_value = self.registered.return_value = self.disk.return_value = version
            self.metadata.return_value = f"{version}\n{version}"
            if version == "1.2.11":
                bootstrap = self.files.pop("MicrosoftEdgeWebview2Setup.exe")
                bootstrap.unlink()
                with self.assertRaisesRegex(RuntimeError, "incomplète"):
                    self.plan()
                self.files["LICENSE.txt"] = bootstrap.with_name("LICENSE.txt")
                self.files["LICENSE.txt"].write_bytes(b"fixture")
            with self.assertRaisesRegex(RuntimeError, "strictement supérieure"):
                self.plan()
        self.files["self-update.ps1"].unlink()
        with self.assertRaisesRegex(RuntimeError, "incomplète"):
            self.plan()
        self.scan.assert_not_called()
        self.install.assert_not_called()

    def test_defender_failure_or_reopening_blocks_msi(self):
        token = self.plan()["confirm"]
        self.scan.side_effect = RuntimeError("Defender")
        with self.assertRaisesRegex(RuntimeError, "Defender"):
            self.plan()
        with self.assertRaisesRegex(RuntimeError, "Defender"):
            self.apply(token)
        self.scan.side_effect = lambda *args: self.state.update(running=True)
        with self.assertRaisesRegex(RuntimeError, "rouverte"):
            self.apply(token)
        self.install.assert_not_called()
        self.assertFalse((u.CACHE / "rustapps/installed.json").exists())
