"""Vérification locale du contrat des produits de la suite, sans installation."""
from dataclasses import replace
import os
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater as u


class SignatureSuite(unittest.TestCase):
    def test_le_binaire_public_refuse_les_resultats_ambigus(self):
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
        self.enterContext(patch.object(u, "CACHE", Path(self.enterContext(tempfile.TemporaryDirectory()))))
        plan = dict(app="sillage", version="0.4.11")
        with patch.object(u, "FROZEN", True), patch.object(u, "run", return_value=""), \
             patch.object(u, "launch_installer") as launch:
            with self.assertRaisesRegex(RuntimeError, "Authenticode"):
                u.install_native(plan, Path("test.exe"))
            launch.assert_not_called()


class OfficialSuite(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root / "cache"))
        self.worker = self.root / "RustApps-Update.exe"
        self.worker.write_bytes(b"fixture")
        self.enterContext(patch.object(u, "FROZEN", True))
        self.enterContext(patch.object(sys, "executable", str(self.worker)))
        self.enterContext(patch.object(u, "installed_suite_worker", return_value=self.worker))
        self.command = self.enterContext(patch.object(u, "run", return_value="NotSigned"))

    def plan(self, key, *, bundle=False):
        pin = u.OFFICIAL_CHROMA_BUNDLE if bundle else u.OFFICIAL_INSTALLERS[key]
        return dict(app=key, native=True, repo=pin.repo, tag=pin.tag, version=pin.version,
                    commit=pin.tag.removeprefix("windows-"), asset=pin.asset, sha256=pin.sha256, size=pin.size,
                    url=f"https://github.com/devnsanchez/{pin.repo}/releases/download/{pin.tag}/{pin.asset}")

    def fixture(self, key):
        pin = u.OFFICIAL_INSTALLERS[key]
        path = self.root / pin.asset
        path.write_bytes(b"synthetic installer")
        self.enterContext(patch.dict(u.OFFICIAL_INSTALLERS, {
            key: replace(pin, sha256=u.digest(path), size=path.stat().st_size)
        }))
        return self.plan(key), path

    def future(self, key):
        baseline = self.plan(key, bundle=key == "chroma")
        version = "8.9.10"
        asset = baseline["asset"].replace(baseline["version"], version)
        path = self.root / asset
        path.write_bytes(b"synthetic new version")
        tag = "v" + version if key in u.VERSION_TAGS else "windows-" + "7" * 40
        plan = dict(baseline, version=version, asset=asset, tag=tag, commit=tag.removeprefix("windows-"),
                    size=path.stat().st_size, sha256=u.digest(path),
                    url=f"https://github.com/devnsanchez/{baseline['repo']}/releases/download/{tag}/{asset}")
        return plan, path

    def test_signed_metadata_authorizes_new_native_releases_without_changing_pins(self):
        with patch.object(sys, "_MEIPASS", str(u.ROOT / "tools"), create=True):
            for key, pin in u.OFFICIAL_INSTALLERS.items():
                with self.subTest(key=key):
                    plan, path = self.future(key)
                    self.command.side_effect = ["NotSigned", "OK"]
                    self.assertEqual(u.verify_suite_publisher(plan, path), "NotSigned")
                    args = self.command.call_args.args
                    self.assertEqual(args[-3].name, "Test-SuiteApproval.ps1")
                    self.assertEqual(args[-2], "-Identity")
                    self.assertEqual(args[-1], " ".join(str(plan[field]) for field in
                                     ("app", "repo", "version", "tag", "asset", "size", "sha256")))
                    self.assertIs(u.OFFICIAL_INSTALLERS[key], pin)
                    path.write_bytes(b"modified")
                    self.command.side_effect = ["NotSigned", "OK"]
                    with self.assertRaisesRegex(RuntimeError, "modifié"):
                        u.verify_suite_publisher(plan, path)

    def test_no_catalogue_for_replacements_or_wrong_origin(self):
        plan, path = self.future("luma")
        with patch.object(sys, "_MEIPASS", str(u.ROOT / "tools"), create=True):
            for changes in (dict(repo="other"), dict(url=plan["url"] + "?x"), dict(commit="0" * 40),
                            dict(sha256=plan["sha256"].upper()), dict(size=True), dict(native=False),
                            dict(asset="other.msi"), dict(source="local-msi"), dict(tag="latest"),
                            dict(version="01.8.0"), dict(version="1.6.1")):
                with self.subTest(changes=changes), self.assertRaises(RuntimeError):
                    u.verify_official_installer(dict(plan, **changes), path)
            self.command.assert_not_called()
            old = self.plan("luma")
            with self.assertRaisesRegex(RuntimeError, "fichier officiel"):
                u.verify_official_installer(dict(old, sha256="d" * 64), self.root / old["asset"])
            self.command.assert_not_called()

    def test_catalogue_revalidated_after_wait_and_unavailable_before_close(self):
        plan, path = self.future("luma")
        with patch.object(sys, "_MEIPASS", str(u.ROOT / "tools"), create=True), \
                patch.object(u, "download"), patch.object(u, "wait_for_exit", return_value=True) as wait, \
                patch.object(u, "registration", return_value=None), patch.object(u, "launch_installer") as launch:
            for failure in ("", "OK\nOK", RuntimeError("private"), OSError("private")):
                with self.subTest(error=failure):
                    self.command.side_effect = ["NotSigned", failure]
                    with self.assertRaisesRegex(RuntimeError, "autorisation signée") as error:
                        u.native_update(plan, path.parent, lambda *args: None, threading.Event(), True)
                    self.assertNotIn("private", str(error.exception))
                    wait.assert_not_called()
                    launch.assert_not_called()
            self.command.side_effect = ["NotSigned", "OK", "NotSigned", "OK", "{" + u.MSI["luma"] + "}\n8.9.10",
                                        "NotSigned", RuntimeError("revoked")]
            with self.assertRaisesRegex(RuntimeError, "autorisation signée"):
                u.native_update(plan, path.parent, lambda *args: None, threading.Event(), True)
            wait.assert_called_once()
            launch.assert_not_called()

    def test_exactement_un_installateur_natif_par_produit(self):
        self.assertEqual(set(u.OFFICIAL_INSTALLERS), set(u.APPS) - {"rustapps"})
        for key, pin in u.OFFICIAL_INSTALLERS.items():
            with self.subTest(key=key):
                self.assertRegex(pin.sha256, r"^[0-9a-f]{64}$")
                self.assertTrue(0 < pin.size <= u.MAX_PACKAGE)
                plan = self.plan(key)
                asset = dict(name=pin.asset, size=pin.size, state="uploaded",
                             digest="sha256:" + pin.sha256, browser_download_url=plan["url"])
                assets = [asset]
                if key == "rustify":
                    assets.append(dict(asset, name="checksums.txt", size=200,
                                       browser_download_url=plan["url"].replace(pin.asset, "checksums.txt")))
                published = dict(draft=False, prerelease=False, assets=assets, tag_name=pin.tag,
                                 published_at="2026-12-30T00:00:00Z")
                offer = dict(app=key, repo=u.APPS[key].repo, **u.release(key, published))
                self.assertTrue(pin.matches(offer, self.root / pin.asset))
                with self.assertRaises(RuntimeError):
                    u.release(key, dict(published, prerelease=True))

    def test_rustmeeter_native_with_checksum_sidecar_requires_the_exact_exe(self):
        plan = self.plan("rustmeeter")
        asset = dict(name=plan["asset"], size=plan["size"], state="uploaded",
                     digest="sha256:" + plan["sha256"], browser_download_url=plan["url"])
        sums = dict(asset, name="SHA256SUMS.txt", size=128,
                    browser_download_url=plan["url"].replace(plan["asset"], "SHA256SUMS.txt"))
        published = dict(draft=False, prerelease=False, assets=[sums, asset],
                         tag_name=plan["tag"], published_at="2026-12-30T00:00:00Z")
        path = self.root / plan["asset"]
        pin = u.OFFICIAL_INSTALLERS["rustmeeter"]

        def accepted():
            offer = u.release("rustmeeter", published)
            self.assertTrue(offer["native"])
            return pin.matches(dict(app="rustmeeter", repo=pin.repo, **offer), path)

        self.assertTrue(accepted())
        asset["digest"] = "sha256:" + "f" * 64
        self.assertFalse(accepted())

    def test_refus_si_un_seul_champ_change(self):
        for key in u.OFFICIAL_INSTALLERS:
            plan = self.plan(key)
            path = self.root / plan["asset"]
            for field in ("version", "repo", "tag", "commit", "asset", "url", "size", "sha256", "native"):
                for value in (None, float(plan[field]) if field == "size" else str(plan[field]) + "x"):
                    with self.subTest(key=key, field=field, value=value), self.assertRaises(RuntimeError):
                        u.verify_official_installer(dict(plan, **{field: value}), path)
            with self.assertRaises(RuntimeError):
                u.verify_official_installer(plan, path.with_name("setup.exe"))

    def test_refus_distingue_version_non_reconnue_et_fichier_different(self):
        for key in ("luma", "rustify", "rustmeeter", "chroma"):
            plan = self.plan(key, bundle=key == "chroma")
            path = self.root / plan["asset"]
            with self.subTest(key=key):
                with self.assertRaisesRegex(RuntimeError, "fichier officiel"):
                    u.validate_installer(dict(plan, sha256="0" * 64), path)
                future = path.with_name(path.name.replace(plan["version"], "99.0.0"))
                with self.assertRaises(RuntimeError) as refused:
                    u.validate_installer(dict(plan, asset=future.name, version="99.0.0"), future)
                message = str(refused.exception)
                self.assertIn("99.0.0", message)
                self.assertIn(plan["version"], message)
                self.assertIn("RustApps", message)
                self.assertNotIn("Authenticode", message)
                self.assertLessEqual(len(message), 180)

    def test_paire_non_signee_avec_relecture_du_paquet(self):
        for key in u.OFFICIAL_INSTALLERS.copy():
            with self.subTest(key=key):
                plan, path = self.fixture(key)
                identity = ("{" + u.MSI[key] + "}\n" if key in u.MSI else "") + plan["version"]
                if key == "rustrecord":
                    identity += "\nRustRecord\nRustRecord\nDisable"
                self.command.side_effect = ["NotSigned", identity, "NotSigned", "NotSigned"]
                with patch.dict(os.environ, RUSTSUITE_SIGNER_SHA256="f" * 64):
                    self.assertEqual(u.validate_installer(plan, path), "NotSigned")
                with patch.object(sys, "executable", str(self.root / "copie.exe")), \
                        self.assertRaisesRegex(RuntimeError, "installé"):
                    u.verify_suite_publisher(plan, path)
                path.write_bytes(b"x" * plan["size"])
                with self.assertRaisesRegex(RuntimeError, "modifié"):
                    u.verify_suite_publisher(plan, path)

    def test_rustrecord_rejects_a_different_manufacturer_or_restart_policy(self):
        for publisher, policy in [("Other", "Disable"), ("RustRecord", "Enable")]:
            self.command.return_value = "{%s}\n0.2.6\nRustRecord\n%s\n%s" % (u.MSI["rustrecord"], publisher, policy)
            with self.assertRaisesRegex(RuntimeError, "Produit ou version"):
                u.verify_native_identity("rustrecord", "0.2.6", self.root / "RustRecord-0.2.6-x64.msi")

    def test_empreinte_seule_ne_remplace_pas_la_taille_ni_le_controle_natif(self):
        plan, path = self.fixture("chroma")
        pin = u.OFFICIAL_INSTALLERS["chroma"]
        with patch.dict(u.OFFICIAL_INSTALLERS, chroma=replace(pin, size=pin.size + 1)), \
                self.assertRaisesRegex(RuntimeError, "Taille"):
            u.verify_suite_publisher(dict(plan, size=pin.size + 1), path)
        self.command.side_effect = ["NotSigned", "{autre-produit}\n1.0.0"]
        with self.assertRaisesRegex(RuntimeError, "Produit ou version"):
            u.validate_installer(plan, path)

    def test_aucun_repli_pour_signature_invalide_ou_resultat_ambigu(self):
        plan, path = self.fixture("sillage")
        for status in ("NotTrusted", "UnknownError", "HashMismatch", "NotSigned\nOK", "", RuntimeError("signature")):
            with self.subTest(status=status), self.assertRaisesRegex(RuntimeError, "Authenticode"):
                self.command.side_effect = [status]
                u.verify_suite_publisher(plan, path)
        self.command.side_effect = ["OK"]
        self.assertEqual(u.verify_suite_publisher(dict(plan, version="2.0.0"), path), "Valid")
        script = self.command.call_args.args[-1]
        self.assertIn("$s.Status -eq 'NotSigned'", script)
        self.assertIn("$s.Status -ne 'Valid'", script)
        self.assertIn("Get-Publisher $env:RP_INSTALLER) -cne $pin", script)
        self.assertIn("Get-Publisher $env:RP_WORKER", script)

    def test_version_retiree_et_assistant_de_developpement_refuses(self):
        plan, path = self.fixture("dorion")
        with self.assertRaisesRegex(RuntimeError, "System.dll"):
            u.verify_suite_publisher(dict(plan, version="7.1.6"), path)
        with patch.object(u, "FROZEN", False), patch.dict(os.environ, RUSTSUITE_SIGNER_SHA256="f" * 64), \
                self.assertRaisesRegex(RuntimeError, "hors de la liste"):
            u.verify_suite_publisher(plan, path)

    def test_refus_avant_fermeture_puis_nouveau_controle_avant_installation(self):
        plan, path = self.fixture("luma")
        report = lambda *args: None
        with patch.object(u, "download"), patch.object(u, "wait_for_exit") as wait, \
                patch.object(u, "registration", return_value=None), patch.object(u, "launch_installer") as launch:
            self.command.side_effect = ["HashMismatch"]
            with self.assertRaisesRegex(RuntimeError, "Authenticode"):
                u.native_update(plan, path.parent, report, threading.Event(), False)
            wait.assert_not_called()
            self.command.side_effect = ["NotSigned", "NotSigned", "{" + u.MSI["luma"] + "}\n" + plan["version"], "NotSigned", "wrong"]
            with self.assertRaisesRegex(RuntimeError, "Produit ou version"):
                u.native_update(plan, path.parent, report, threading.Event(), False)
            wait.assert_called_once()
            launch.assert_not_called()
