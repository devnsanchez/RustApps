"""Vérification locale du contrat des huit produits, sans installation."""
import os
from pathlib import Path
import sys
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater as u


class SignatureSuite(unittest.TestCase):
    def test_le_binaire_public_refuse_toutes_les_versions_non_signees(self):
        self.assertEqual(set(u.SUITE_SIGNED_FROM), set(u.APPS) - {"rustapps"})
        for key in u.SUITE_SIGNED_FROM:
            for version in ("0.0.1", "99.0.1"):
                with self.subTest(key=key, version=version), patch.object(u, "FROZEN", True), \
                     patch.dict(os.environ, RUSTSUITE_SIGNER_SHA256="f" * 64), \
                     patch.object(u, "run", return_value="OK\nunexpected") as run:
                    with self.assertRaisesRegex(RuntimeError, "Authenticode"):
                        u.verify_suite_publisher(dict(app=key, version=version), Path("test.msi"))
                    self.assertIn("Get-Publisher $env:RP_WORKER", run.call_args.args[-1])
                    self.assertNotIn("RP_EXPECTED", run.call_args.kwargs["env"])
                    self.assertEqual(run.call_args.kwargs["env"]["RP_WORKER"], sys.executable)

    def test_aucun_secret_ou_chemin_brut_en_cas_de_refus(self):
        plan = dict(app="luma", version="0.5.8")
        with patch.object(u, "FROZEN", True), patch.object(u, "run", side_effect=RuntimeError("private")):
            with self.assertRaises(RuntimeError) as ctx:
                u.validate_installer(plan, Path("RustPilot-luma-0.5.8-windows-x64.msi"))
            self.assertIn("Authenticode", str(ctx.exception))
            self.assertNotIn("private", str(ctx.exception))

    def test_reference_de_developpement(self):
        for key, threshold in u.SUITE_SIGNED_FROM.items():
            plan = dict(app=key, version=".".join(map(str, threshold)))
            with self.subTest(key=key), patch.object(u, "FROZEN", False), \
                 patch.dict(os.environ, RUSTSUITE_SIGNER_SHA256="0" * 64), patch.object(u, "run") as run:
                with self.assertRaisesRegex(RuntimeError, "référence"):
                    u.verify_suite_publisher(plan, Path("test.exe"))
                run.assert_not_called()
                os.environ["RUSTSUITE_SIGNER_SHA256"] = "D" * 64
                run.return_value = "OK"
                u.verify_suite_publisher(plan, Path("test.exe"))
                self.assertEqual(run.call_args.kwargs["env"]["RP_EXPECTED"], "d" * 64)

    def test_refus_juste_avant_installation(self):
        plan = dict(app="sillage", version="0.4.11")
        with patch.object(u, "FROZEN", True), patch.object(u, "run", return_value=""), \
             patch.object(u, "launch_installer") as launch:
            with self.assertRaisesRegex(RuntimeError, "Authenticode"):
                u.install_native(plan, Path("test.exe"))
            launch.assert_not_called()
