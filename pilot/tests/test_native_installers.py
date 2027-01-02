"""Essais sans interface, sans installation ni accès à une application ouverte."""
import hashlib
from dataclasses import replace
import io
import json
from pathlib import Path
import sys
import tempfile
import threading
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "tools"))
import updater as u
import repair_rustapps as local
import rustify_msi as reader


def publication(key, version=None):
    if version is None:
        version = "1.2.5" if key == "rustapps" else "1.2.3"
    tag = "v" + version if key in ("rustmeeter", "rustify", "rustrecord") else "windows-" + "c" * 40
    name = {
        "rustapps": f"RustApps-{version}-x64.msi",
        "rustify": f"RustIfy-v{version}-x86_64-pc-windows-msvc.msi",
        "rustrecord": f"RustRecord-{version}-x64.msi",
        "sillage": f"RustChrome-Setup-{version}-x64.exe",
        "rustmeeter": f"RustMeeter-{version}-windows-x64-setup.exe",
        "dorion": f"RustPilot-dorion-{version}-windows-x64-setup.exe",
    }.get(key, f"RustPilot-{key}-{version}-windows-x64.msi")
    url = f"https://github.com/devnsanchez/{u.APPS[key].repo}/releases/download/{tag}/{name}"
    sha = hashlib.sha256(b"abc").hexdigest()
    assets = [dict(name=name, state="uploaded", browser_download_url=url, size=3, digest="sha256:" + sha)]
    if key == "rustify":
        sums = f"{sha}  {name}\n".encode()
        assets.append(dict(name="checksums.txt", state="uploaded", browser_download_url=url.replace(name, "checksums.txt"),
                           size=len(sums), digest="sha256:" + hashlib.sha256(sums).hexdigest()))
    return dict(tag_name=tag, draft=False, prerelease=False, published_at="2026-12-27T14:00:00Z", assets=assets)


class NativeInstallerTests(unittest.TestCase):
    def setUp(self):
        self.root = Path(self.enterContext(tempfile.TemporaryDirectory()))
        self.enterContext(patch.object(u, "CACHE", self.root))
        self.run = self.enterContext(patch.object(u, "run", side_effect=AssertionError("Commande imprévue")))

    def test_native_assets_for_every_project(self):
        for key in u.APPS:
            with self.subTest(key=key):
                remote = u.release(key, publication(key))
                self.assertTrue(remote["native"])
                self.assertFalse(u.newer(key, remote, remote["version"], {}, "local"))
                self.assertFalse(u.newer(key, remote, "1.2.6", {}, "local"))
                self.assertTrue(u.newer(key, remote, "1.2.2", {}, "local"))
                duplicate = publication(key)
                duplicate["assets"] *= 2
                with self.assertRaises(RuntimeError):
                    u.release(key, duplicate)

    def test_rustrecord_requires_a_single_versioned_msi_for_the_batch(self):
        release = publication("rustrecord", "0.2.6")
        asset = release["assets"][0]
        sources = dict(asset, name="RustRecord-0.2.6-sources.zip")
        offer = u.release("rustrecord", dict(release, assets=[sources, asset]))
        self.assertEqual(offer["commit"], "v0.2.6")
        self.assertEqual(offer["asset"], "RustRecord-0.2.6-x64.msi")
        self.assertNotIn("rustrecord", u.ORIGINALS)
        intent = dict(app="rustrecord", commit=offer["commit"], before="0" * 64, job="1" * 32,
                      sha256=offer["sha256"], setup_sha256="", close_pid="0")
        self.assertEqual(u.batch_request("rustrecord", json.dumps(intent)), intent)
        with self.assertRaises(RuntimeError):
            u.batch_request("rustrecord", json.dumps(dict(intent, commit="c" * 40)))
        for variant in (dict(tag_name="v0.2.7"), dict(assets=[sources]), dict(assets=[asset, dict(asset, name="other.msi")]),
                        dict(assets=[dict(asset, browser_download_url=asset["browser_download_url"].replace(
                            "/devnsanchez/", "/another/"))])):
            with self.subTest(variant=variant), self.assertRaises(RuntimeError):
                u.release("rustrecord", dict(release, **variant))

    def test_rustrecord_public_html_fallback_requires_the_same_msi(self):
        release = publication("rustrecord", "0.2.6")
        asset = release["assets"][0]
        base = "https://github.com/devnsanchez/RustRecord/releases/"
        fragment = base + "expanded_assets/v0.2.6"
        def request(url, *, accept=None, method="GET"):
            if url.startswith(base + "latest?check="):
                body = f'<relative-time datetime="{release["published_at"]}"><include-fragment src="{fragment}">'
                response = io.BytesIO(body.encode())
                response.geturl = lambda: base + "tag/v0.2.6"
            elif url == fragment:
                body = "".join(f'<li><a href="/devnsanchez/RustRecord/releases/download/v0.2.6/{name}"></a>'
                               f'<span>{asset["digest"]}</span></li>' for name in names)
                response = io.BytesIO(body.encode())
                response.geturl = lambda: fragment
            else:
                self.assertEqual((method, url), ("HEAD", asset["browser_download_url"]))
                response = io.BytesIO()
                response.headers = {"Content-Length": str(asset["size"])}
            return response
        names = ["RustRecord-0.2.6-sources.zip", asset["name"]]
        with patch.object(u, "request", side_effect=request):
            self.assertEqual(u.release("rustrecord", u.public_release("rustrecord")), u.release("rustrecord", release))
            names.append("RustRecord-0.2.7-x64.msi")
            with self.assertRaises(RuntimeError):
                u.public_release("rustrecord")

    def test_rustrecord_confirms_private_installation_before_offering_the_new_msi(self):
        key = "rustrecord"
        app = replace(u.APPS[key], target=self.root / "Programs/RustRecord")
        app.target.mkdir(parents=True)
        self.assertEqual(app.exe, "RustRecord.exe")
        self.run.side_effect = None
        with patch.dict(u.APPS, {key: app}), patch.object(u, "latest", return_value=publication(key, "0.2.6")), \
             patch.object(u, "status", return_value=dict(running=True, online=True, instance=dict(pid=21))), \
             patch.object(u, "disk_version", return_value="0.2.4.0"), patch.object(u, "registration", return_value=None) as reg, \
             patch.object(u, "rustify_msi", return_value=reader), patch.object(reader, "installed_version", return_value=None) as msi:
            self.assertTrue(u.fetch(key)["install"])
            (app.target / app.exe).write_bytes(b"fixture")
            for marker, registered in [(None, None), ("0.2.4", None), ("0.2.3", "0.2.3")]:
                reg.return_value, msi.return_value = marker, registered
                with self.assertRaisesRegex(RuntimeError, "MSI de RustRecord"):
                    u.fetch(key)
            reg.return_value = msi.return_value = "0.2.4"
            plan = u.fetch(key)
            msi.assert_called_with("BB703871-0988-4D0F-B62B-BFA2F61FA3EB")
            self.assertFalse(plan["current"] or plan["install"] or plan["migration"])
            self.assertEqual(plan["close_pid"], 0)
            self.run.assert_called_with(u.PILOT, "list", key, "state")

    def test_rustrecord_closed_installs_per_user_and_rechecks_before_msiexec(self):
        key = "rustrecord"
        app = replace(u.APPS[key], target=self.root / "Programs/RustRecord")
        version = "0.2.6"
        plan = dict(u.release(key, publication(key, version)), app=key, before=None, disk_version=None)
        path = self.root / plan["asset"]
        path.write_bytes(b"abc")
        (self.root / key).mkdir()
        def install(command, *args, **kwargs):
            self.assertEqual(command.name, "msiexec.exe")
            self.assertEqual(args, ("/i", path, "/qn", "/norestart", "REBOOT=ReallySuppress",
                                    "MSIRESTARTMANAGERCONTROL=Disable"))
            app.target.mkdir(parents=True)
            for name in (app.exe, "README.md", "Notices.txt", "rustpilot.json"):
                (app.target / name).write_bytes(b"fixture")
            reg.return_value = msi.return_value = version
        self.run.side_effect = install
        with patch.dict(u.APPS, {key: app}), patch.object(u, "verify_suite_publisher", return_value="Valid"), \
             patch.object(u, "status", side_effect=[dict(running=False), dict(running=True)]) as status, \
             patch.object(u, "disk_version", return_value=version), patch.object(u, "registration", return_value=None) as reg, \
             patch.object(u, "rustify_msi", return_value=reader), patch.object(reader, "installed_version", return_value=None) as msi:
            with self.assertRaisesRegex(RuntimeError, "rouvert"):
                u.install_native(plan, path)
            self.run.assert_not_called()
            status.side_effect = None
            status.return_value = dict(running=False)
            self.assertFalse(u.install_native(plan, path))
            self.run.assert_called_once()
            self.assertEqual(json.loads((self.root / key / "installed.json").read_bytes())["commit"], "v0.2.6")

    def test_withdrawn_rustapps_release_is_never_an_offer_or_installable(self):
        withdrawn = ("86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e",
                     "a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7",
                     "f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50",
                     "4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9",
                     "1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4",
                     "7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8")
        for version, sha in (("1.2.2", "b" * 64), ("1.2.3", "b" * 64), ("1.2.4", "b" * 64),
                             ("1.2.7", "b" * 64), ("1.2.33", "b" * 64), ("1.2.34", "b" * 64),
                             *(("1.2.5", digest) for digest in withdrawn)):
            data = publication("rustapps", version)
            data["assets"][0]["digest"] = "sha256:" + sha
            with self.subTest(version=version), self.assertRaisesRegex(RuntimeError, "retirée"):
                u.release("rustapps", data)
            with self.assertRaisesRegex(RuntimeError, "retirée"):
                u.validate_installer(dict(app="rustapps", version=version, sha256=sha),
                                     self.root / data["assets"][0]["name"])
        self.run.assert_not_called()
        self.assertEqual(u.release("rustapps", publication("rustapps", "1.2.1"))["version"], "1.2.1")
        with self.assertRaises(RuntimeError):
            u.release("rustapps", publication("rustapps", "1.2.04"))

    def prepare_missing_desktop(self):
        # Les MSI de ces tests ne contiennent que trois octets. Les contrôles
        # de fichiers et leurs erreurs sont couverts par test_rustapps_defender.
        self.enterContext(patch.object(u, "scan_rustapps", return_value=dict(
            Hashes={"RustApps.exe": hashlib.sha256(b"new").hexdigest()})))
        self.after = self.enterContext(patch.object(u, "verify_installed_rustapps"))
        app = replace(u.APPS["rustapps"], target=self.root / "Programs/RustApps")
        self.enterContext(patch.dict(u.APPS, rustapps=app))
        (app.target / "RustPilot").mkdir(parents=True)
        for name in ("rustapps-cli.exe", "self-update.ps1", "RustPilot/rustpilot.exe",
                     "RustPilot/RustApps-Update.exe", "RustPilot/MicrosoftEdgeWebview2Setup.exe",
                     "RustPilot/Python-Tcl-Tk.txt"):
            (app.target / name).write_bytes(b"fixture")
        self.enterContext(patch.dict(u.os.environ))
        self.enterContext(patch.object(sys, "argv", ["updater", "rustapps", "--install-closed"]))
        self.output = self.enterContext(patch.object(sys, "stdout", io.StringIO()))
        self.status = self.enterContext(patch.object(u, "status", return_value={"running": False}))
        self.busy = self.enterContext(patch.object(u, "original_busy", return_value=False))
        self.registration = self.enterContext(patch.object(u, "registration", return_value="1.2.4"))
        self.enterContext(patch.object(u, "rustify_msi", return_value=reader))
        self.msi = self.enterContext(patch.object(reader, "installed_version"))
        self.msi.return_value = "1.2.4"
        self.enterContext(patch.object(u, "latest", return_value=publication("rustapps", "1.2.5")))
        self.enterContext(patch.object(u, "disk_version", return_value="1.2.5"))
        self.enterContext(patch.object(u, "request", return_value=io.BytesIO(b"abc")))
        self.enterContext(patch.object(u, "reopen", side_effect=AssertionError("Réouverture imprévue")))
        self.run.side_effect = None
        return app.target

    def test_repair_uses_registered_layout_even_when_upgrading_past_1_2_10(self):
        base = self.prepare_missing_desktop()
        plan = dict(app="rustapps", before=None, native=True, version="1.2.12", sha256="d" * 64)
        self.registration.return_value = self.msi.return_value = "1.2.10"
        self.assertEqual(u.rustapps_repair_version(plan), "1.2.10")
        self.registration.return_value = self.msi.return_value = "1.2.11"
        with self.assertRaisesRegex(RuntimeError, "composants"):
            u.rustapps_repair_version(plan)
        (base / "RustPilot/MicrosoftEdgeWebview2Setup.exe").unlink()
        (base / "RustPilot/LICENSE.txt").write_bytes(b"fixture")
        self.assertEqual(u.rustapps_repair_version(plan), "1.2.11")
        self.registration.return_value = self.msi.return_value = "1.2.10"
        with self.assertRaisesRegex(RuntimeError, "composants"):
            u.rustapps_repair_version(plan)
        self.run.assert_not_called()

    def test_closed_repair_upgrades_registered_rustapps_without_reopening(self):
        base = self.prepare_missing_desktop()
        def command(path, *args, **kwargs):
            if path == u.PILOT:
                self.assertEqual(args, ("list", "rustapps", "state"))
            elif path.name == "powershell.exe":
                self.assertNotIn("RP_MSI", kwargs["env"])
                return "{" + u.MSI["rustapps"] + "}\n1.2.5"
            else:
                self.assertEqual(path.name, "msiexec.exe")
                self.assertEqual(args[0], "/i")
                self.assertIn("/qn", args)
                self.assertIn("/norestart", args)
                self.assertEqual(args[1].read_bytes(), b"abc")
                self.registration.return_value = "1.2.5"
                (base / "RustApps.exe").write_bytes(b"new")
        self.run.side_effect = command
        u.main()
        self.assertEqual(json.loads(self.output.getvalue()),
                         dict(app="rustapps", installed=True, version="1.2.5"))
        self.after.assert_called_once()
        self.assertEqual(self.msi.call_count, 2)
        self.msi.assert_called_with(u.MSI["rustapps"])
        self.assertEqual(self.busy.call_count, 2)
        self.busy.assert_called_with("RustApps,rustapps-cli")

    def test_closed_repair_rejects_new_install_downgrade_and_incomplete_components(self):
        base = self.prepare_missing_desktop()
        with patch.object(u, "apply") as apply:
            for user, msi in ((None, None), ("1.2.4", None), ("1.2.4", "1.2.3"),
                              ("1.2.5", "1.2.5"), ("1.2.6", "1.2.6"), ("?", "?")):
                self.registration.return_value = user
                self.msi.return_value = msi
                with self.subTest(user=user, msi=msi), self.assertRaises(RuntimeError):
                    u.main()
            self.registration.return_value = self.msi.return_value = "1.2.4"
            self.status.return_value = {"running": True}
            with self.assertRaises(RuntimeError):
                u.main()
            self.status.return_value = {"running": False}
            self.busy.return_value = True
            with self.assertRaisesRegex(RuntimeError, "CLI active"):
                u.main()
            self.busy.return_value = False
            (base / "rustapps-cli.exe").unlink()
            with self.assertRaisesRegex(RuntimeError, "composants"):
                u.main()
            for key in u.APPS.keys() - {"rustapps"}:
                with self.subTest(key=key), patch.object(sys, "argv", ["updater", key, "--install-closed"]), \
                     patch.object(u, "fetch", return_value=dict(app=key, running=False, install=True)), \
                     self.assertRaises(RuntimeError):
                    u.main()
            apply.assert_not_called()

    def test_closed_repair_rechecks_msi_after_download(self):
        self.prepare_missing_desktop()
        self.msi.side_effect = ["1.2.4", None]
        with patch.object(u, "validate_installer") as validate, self.assertRaisesRegex(RuntimeError, "MSI"):
            u.main()
        validate.assert_called_once()
        self.run.assert_called_once_with(u.PILOT, "list", "rustapps", "state")

    def local_fixture(self):
        base = self.prepare_missing_desktop()
        for key in (u.BATCH_ENV, "RUSTPILOT_UPDATE_STARTUP", "RUSTAPPS_DATA", "RUSTPILOT_CLOSED_ONLY"):
            u.os.environ.pop(key, None)
        path = self.root / "RustApps-1.2.8-x64.msi"
        path.write_bytes(b"fixture")
        self.registration.return_value = self.msi.return_value = "1.2.7"
        self.status.return_value = dict(running=False, installed=False, online=True)
        self.enterContext(patch.object(u, "latest", side_effect=AssertionError("Accès réseau imprévu")))
        self.enterContext(patch.object(u, "wait_for_exit", side_effect=AssertionError("Fermeture imprévue")))
        self.enterContext(patch.object(u, "disk_version", return_value="1.2.8"))

        def command(exe, *args, **kwargs):
            if exe.name == "powershell.exe":
                self.assertEqual(kwargs["env"], {"RP_INSTALLER": str(path)})
                return "{" + u.MSI["rustapps"] + "}\n1.2.8"
            self.assertEqual(exe.name, "msiexec.exe")
            self.assertEqual(args, ("/i", path, "/qn", "/norestart", "REBOOT=ReallySuppress",
                                    "MSIRESTARTMANAGERCONTROL=Disable"))
            self.assertEqual(u.os.environ["RUSTPILOT_CLOSED_ONLY"], "1")
            self.registration.return_value = self.msi.return_value = "1.2.8"
            self.status.return_value["installed"] = True
            (base / "RustApps.exe").write_bytes(b"new")
        self.run.side_effect = command
        return path, u.digest(path)

    def test_local_repair_plan_confirmation_and_offline_receipt(self):
        path, sha = self.local_fixture()
        plan = local.main(["--plan-repair-msi", str(path), sha.upper()])
        self.assertEqual((plan["action"], plan["current"], plan["version"], plan["sha256"]),
                         ("updates.plan", "1.2.7", "1.2.8", sha))
        self.assertFalse(plan["reopen"])
        self.assertTrue(plan["closed_only"])
        self.assertEqual(self.run.call_count, 1)
        self.assertFalse((self.root / "rustapps/installed.json").exists())
        result = local.main(["--repair-msi", str(path), sha, plan["confirm"]])
        self.assertTrue(result["installed"])
        self.assertFalse(result["running"])
        self.assertFalse(result["reboot_required"])
        receipt = json.loads((self.root / "rustapps/installed.json").read_text())
        self.assertEqual((receipt["source"], receipt["commit"], receipt["published"],
                          receipt["asset_sha256"]), ("local-msi", None, "", sha))

    def test_local_repair_rejects_changes_to_file_confirmation_version_or_session(self):
        path, sha = self.local_fixture()
        token = local.repair(path, sha)["confirm"]
        with patch.object(u, "install_native") as install:
            with self.assertRaisesRegex(RuntimeError, "Confirmation"):
                local.repair(path, sha, "invalid")
            self.registration.return_value = self.msi.return_value = "1.2.6"
            with self.assertRaisesRegex(RuntimeError, "Confirmation"):
                local.repair(path, sha, token)
            self.registration.return_value = self.msi.return_value = "1.2.7"
            self.status.return_value["running"] = True
            with self.assertRaisesRegex(RuntimeError, "fermé"):
                local.repair(path, sha, token)
            self.status.return_value["running"] = False
            path.write_bytes(b"changed")
            with self.assertRaisesRegex(RuntimeError, "modifié"):
                local.repair(path, sha, token)
            with self.assertRaisesRegex(RuntimeError, "Confirmation"):
                local.repair(path, u.digest(path), token)
            install.assert_not_called()

    def test_local_repair_refuses_embedded_automatic_and_incomplete_commands(self):
        path, sha = self.local_fixture()
        with self.assertRaises(RuntimeError):
            local.main(["--repair-msi", str(path), sha])
        with patch.object(u, "FROZEN", True), self.assertRaises(RuntimeError):
            local.repair(path, sha)
        for name in (u.BATCH_ENV, "RUSTPILOT_UPDATE_STARTUP", "RUSTAPPS_DATA"):
            with patch.dict(u.os.environ, {name: "1"}), self.assertRaises(RuntimeError):
                local.repair(path, sha)
        self.run.assert_not_called()

    def test_stale_receipt_after_restore_does_not_mask_a_verified_upgrade(self):
        for key in ("luma", "sillage", "chroma", "rustapps"):
            with self.subTest(key=key):
                remote = u.release(key, publication(key))
                last = dict(sha256="a" * 64, published="2027-01-02T00:00:00Z")
                self.assertTrue(u.newer(key, remote, "1.2.1", last, "b" * 64))
                self.assertTrue(u.newer(key, remote, "1.2.1.0", last, "b" * 64))
                self.assertFalse(u.newer(key, remote, "1.2.1", last, "a" * 64))
                for disk in (None, "?", "1.2.1-rc", remote["version"], "1.2.6"):
                    self.assertFalse(u.newer(key, remote, disk, last, "b" * 64))

    def test_renamed_programs_preserve_earlier_installations(self):
        for key, name, previous in (("luma", "RustFlix", "Luma Plex/Luma.exe"),
                                    ("rustmeeter", "RustMeeter", "Ondes/RustMeeter.exe")):
            app = replace(u.APPS[key], target=self.root / name)
            current, old = app.target / app.exe, self.root / previous
            with patch.dict(u.APPS, {key: app}):
                self.assertEqual(u.program_path(key), current)
                old.parent.mkdir()
                old.write_bytes(b"old")
                self.assertEqual(u.program_path(key), old)
                current.parent.mkdir()
                current.write_bytes(b"new")
                with self.assertRaisesRegex(RuntimeError, "Deux installations"):
                    u.program_path(key)
                old.unlink()
                self.assertEqual(u.program_path(key), current)
                if key == "luma":
                    self.assertEqual(u.installer_target(key, "0.5.0"), old)
                    self.assertEqual(u.installer_target(key, "0.5.1"), current)

    def test_ruststeam_migration_and_legacy_release(self):
        app = replace(u.APPS["aurora"], target=self.root / "RustSteam")
        old = self.root / "Aurora Multi-comptes/aurora.exe"
        new = app.target / "ruststeam.exe"
        old.parent.mkdir()
        old.write_bytes(b"MZprevious")
        self.assertEqual(app.title, "RustSteam")
        self.assertEqual(app.repo, "RustSteam")
        self.assertEqual(app.folder, "Aurora")
        self.assertEqual(u.installer_pattern("aurora"), r"RustPilot-aurora-(\d+\.\d+\.\d+)-windows-x64\.msi")
        self.enterContext(patch.dict(u.APPS, aurora=app))
        self.enterContext(patch.object(u, "status", return_value={"running": False}))
        registered = self.enterContext(patch.object(u, "registration", return_value="1.0.1"))
        latest = self.enterContext(patch.object(u, "latest", return_value=publication("aurora", "1.0.1")))

        def command(path, *args, **kwargs):
            if path == u.PILOT:
                self.assertEqual(args, ("list", "aurora", "state"))
            elif path.name == "powershell.exe":
                return "1.0.2" if Path(kwargs["env"]["RUSTPILOT_UPDATE_FILE"]) == new else "1.0.1"
            else:
                self.assertEqual(path.name, "msiexec.exe")
                registered.return_value = "1.0.2"
                app.target.mkdir()
                new.write_bytes(b"MZupdated")
                for name in ("ruststeam-html-helper.exe", "SDL3.dll", "steamclient.dll", "steamclient32.dll", "steamhost.exe"):
                    (app.target / name).write_bytes(b"MZ")

        self.run.side_effect = command
        self.assertEqual(u.program_path("aurora"), old)
        for name in ("aurora-html-helper.exe", "SDL3.dll", "steamclient.dll", "steamclient32.dll", "steamhost.exe"):
            (old.parent / name).write_bytes(b"MZ")
        self.assertEqual(u.files("aurora", self.root, self.root), {old: self.root / "aurora.exe"})
        self.assertTrue(u.fetch("aurora")["current"])
        latest.return_value = publication("aurora", "1.0.2")
        plan = u.fetch("aurora")
        self.assertTrue(plan["migration"])
        self.assertFalse(plan["current"])
        self.assertEqual(plan["asset"], "RustPilot-aurora-1.0.2-windows-x64.msi")
        u.install_native(plan, self.root / plan["asset"])
        self.assertEqual(u.program_path("aurora"), new)
        self.assertEqual(old.read_bytes(), b"MZprevious")
        self.assertTrue(u.fetch("aurora")["current"])
        latest.return_value = publication("aurora", "1.0.1")
        self.assertTrue(u.fetch("aurora")["current"])

    def test_rustcord_installs_the_full_client_on_an_empty_machine(self):
        app = replace(u.APPS["dorion"], target=self.root / "Dorion")
        self.assertEqual((app.repo, app.exe), ("RustCord", "RustCord.exe"))
        plan = dict(app="dorion", before=None, version="7.1.1")
        self.enterContext(patch.dict(u.APPS, dorion=app))
        self.enterContext(patch.object(u, "status", return_value={"running": False}))
        self.enterContext(patch.object(u, "registration", return_value=plan["version"]))
        self.enterContext(patch.object(u, "disk_version", return_value=plan["version"]))
        receipt = self.enterContext(patch.object(u, "remember"))
        def setup(*args, **kwargs):
            app.target.mkdir()
            (app.target / app.exe).write_bytes(b"MZ")
            (app.target / "Uninstall.exe").write_bytes(b"MZ")
        self.run.side_effect = setup
        u.install_native(plan, self.root / "setup.exe")
        receipt.assert_called_once_with(plan)
        self.assertFalse((self.root / "DorionBandeau").exists())

    def test_renamed_repositories_require_canonical_download_urls(self):
        for key, repo, old, folder in (
            ("luma", "RustFlix", "luma-plex", "Plex RUST"),
            ("sillage", "RustChrome", "Sillage", "Navigateur RUST"),
            ("chroma", "RustCore-Chroma", "ChromaApps", "ChromaApps"),
        ):
            with self.subTest(key=key):
                self.assertEqual(u.APPS[key].folder, folder)
                response = io.BytesIO(json.dumps(publication(key)).encode())
                with patch.object(u, "request", return_value=response) as request:
                    data = u.latest(key)
                request.assert_called_once_with(f"https://api.github.com/repos/devnsanchez/{repo}/releases/latest")
                plan = u.release(key, data)
                self.assertEqual(plan["url"], f"https://github.com/devnsanchez/{repo}/releases/download/"
                                              f"{plan['tag']}/{plan['asset']}")
                data["assets"][0]["browser_download_url"] = plan["url"].replace(f"/{repo}/", f"/{old}/")
                with self.assertRaisesRegex(RuntimeError, "Origine"):
                    u.release(key, data)

    def test_browser_setup_and_legacy_publication(self):
        release = publication("sillage", "0.4.6")
        remote = u.release("sillage", release)
        self.assertIn("/devnsanchez/RustChrome/", remote["url"])
        self.assertEqual(remote["asset"], "RustChrome-Setup-0.4.6-x64.exe")
        for field in ("name", "browser_download_url"):
            release["assets"][0][field] = release["assets"][0][field].replace("RustChrome-Setup-", "Sillage-Setup-")
        self.assertIsNone(u.release("sillage", release))
        with patch.object(u, "registration", return_value=str(self.root / "other")), \
             self.assertRaisesRegex(RuntimeError, "non reconnu"):
            u.program_path("sillage")

    def test_browser_clean_install_and_upgrade_in_place(self):
        for dirname, previous in [("RustChrome", None), ("Sillage", "Sillage.exe"), ("Sillage", "RustChrome.exe")]:
            with self.subTest(previous=previous), tempfile.TemporaryDirectory(dir=self.root) as d:
                root = Path(d)
                base = root / dirname
                app = replace(u.APPS["sillage"], target=root / "RustChrome")
                base.mkdir()
                if previous:
                    (base / previous).write_bytes(b"MZold")
                registry = {"InstallLocation": str(base), None: "0.4.5"} if previous else {}
                def registered(key, field=None):
                    self.assertEqual(key, "sillage")
                    return registry.get(field)

                def command(path, *args, **kwargs):
                    if path == u.PILOT:
                        self.assertEqual(args, ("list", "sillage", "state"))
                    elif path.name == "powershell.exe":
                        expected = previous if registry[None] == "0.4.5" else "RustChrome.exe"
                        self.assertEqual(kwargs["env"]["RUSTPILOT_UPDATE_FILE"], str(base / expected))
                        return registry[None]
                    else:
                        self.assertEqual(path, root / "RustChrome-Setup-0.4.6-x64.exe")
                        self.assertEqual(args, ("/S",))
                        registry.update({"InstallLocation": str(base), None: "0.4.6"})
                        if previous:
                            (base / previous).unlink()
                        (base / "RustChrome.exe").write_bytes(b"MZnew")
                        (base / "extension").mkdir()
                        (base / "extension/manifest.json").write_text(json.dumps(
                            dict(name="RustChrome", version_name="0.4.6")))
                        (base / "engine/Chrome-bin").mkdir(parents=True)
                        (base / "engine/Chrome-bin/RustChrome.exe").write_bytes(b"MZengine")

                with patch.dict(u.APPS, sillage=app), patch.object(u, "CACHE", root / "cache"), \
                     patch.object(u, "registration", side_effect=registered), patch.object(u, "run", side_effect=command), \
                     patch.object(u, "latest", return_value=publication("sillage", "0.4.6")), \
                     patch.object(u, "status", return_value={"running": False}):
                    plan = u.fetch("sillage")
                    self.assertEqual(plan["install"], previous is None)
                    self.assertEqual(plan["migration"], previous == "Sillage.exe")
                    self.assertEqual(plan["before"], hashlib.sha256(b"MZold").hexdigest() if previous else None)
                    u.install_native(plan, root / plan["asset"])
                    self.assertEqual(u.program_path("sillage"), base / "RustChrome.exe")
                    self.assertTrue(u.fetch("sillage")["current"])
                    receipt = json.loads((u.CACHE / "sillage/installed.json").read_bytes())
                    self.assertEqual(receipt["sha256"], hashlib.sha256(b"MZnew").hexdigest())

    def test_browser_partial_upgrade_cannot_keep_legacy_engine(self):
        app = replace(u.APPS["sillage"], target=self.root / "RustChrome")
        base = self.root / "Sillage"
        engine = base / "engine/Chrome-bin"
        (engine / "1.2.3.4").mkdir(parents=True)
        (engine / "1.2.3.4/chrome.dll").write_bytes(b"MZ")
        (engine / "chrome.exe").write_bytes(b"MZold")
        (base / "RustChrome.exe").write_bytes(b"MZnew")
        (self.root / "engine-release.json").write_text(json.dumps({"tag": "v1.2.3.4-r1"}))
        (self.root / "extension").mkdir()
        (self.root / "extension/manifest.json").write_text("{}")
        with patch.dict(u.APPS, sillage=app), patch.object(u, "registration", return_value=str(base)), \
             self.assertRaisesRegex(RuntimeError, "installateur complet"):
            u.files("sillage", self.root, self.root)

    def test_startup_offers_only_newer_versions_even_before_migration(self):
        for key in u.APPS:
            with self.subTest(key=key), patch.object(u, "window") as window, \
                 patch.object(u, "status", return_value={"running": True}), \
                 patch.object(u, "fetch") as fetch, patch.object(u.time, "sleep") as pause:
                plan = dict(u.release(key, publication(key)), current=False, migration=True,
                            pending=False, before="local")
                for version in (plan["version"], "1.2.6"):
                    fetch.return_value = dict(plan, disk_version=version)
                    u.startup(key)
                window.assert_not_called()
                fetch.return_value = dict(plan, disk_version="1.2.2")
                u.startup(key)
                window.assert_called_once_with(key, fetch.return_value)
                pause.assert_not_called()

    def test_automatic_notification_is_per_product_and_version(self):
        plan = dict(current=False, pending=False, version="1.2.4")
        with patch.object(u, "window") as window, patch.object(u, "fetch", return_value=plan), \
             patch.object(u, "status", return_value={"running": True}), patch.object(u.time, "time", return_value=100):
            u.startup("luma")
            u.startup("luma")
            u.startup("chroma")
            self.assertEqual(window.call_count, 2)
            plan["version"] = "1.2.5"
            u.startup("luma")
            self.assertEqual(window.call_count, 3)
        path = self.root / "luma" / "notification.json"
        self.assertTrue(u.recently_notified(path, "1.2.5", 86499))
        self.assertFalse(u.recently_notified(path, "1.2.5", 86500))
        self.assertFalse(u.recently_notified(path, "1.2.5", 99))
        path.write_text("{", encoding="utf-8")
        self.assertFalse(u.recently_notified(path, "1.2.5", 101))

    def test_only_exact_manifest_names(self):
        for item in ("name", "browser_download_url", "digest", "state"):
            meta = publication("chroma")
            meta["assets"][0][item] = "unknown"
            with self.assertRaises(RuntimeError):
                u.release("chroma", meta)
        meta = publication("rustmeeter")
        meta["tag_name"] = "v1.2.4"
        with self.assertRaises(RuntimeError):
            u.release("rustmeeter", meta)

    def test_verified_download_reports_exact_bytes(self):
        data = b"x" * 530001
        plan = dict(native=True, size=len(data), sha256=hashlib.sha256(data).hexdigest(), url="test")
        events = []
        path = self.root / "example.msi"
        with patch.object(u, "request", return_value=io.BytesIO(data)):
            u.download(plan, path, threading.Event(), lambda *args: events.append(args))
        self.assertEqual([x[-2] for x in events], [262144, 524288, len(data)])
        self.assertEqual(events[-1][-1], len(data))
        with u.locked_installer(path, plan["sha256"]):
            with self.assertRaises(PermissionError):
                path.write_bytes(b"bad")
        path.write_bytes(b"bad")
        with self.assertRaises(RuntimeError), u.locked_installer(path, plan["sha256"]):
            self.fail("Paquet modifié")

    def test_no_forced_exit_and_no_commands_during_transfer(self):
        cancel = threading.Event()
        info = dict(online=True, running=True, pid=42)
        self.assertFalse(u.request_exit("dorion", info, cancel))
        self.assertFalse(u.request_exit("luma", dict(info, online=False), cancel))
        state = dict(busy=False, playing=False, launching=False, has_transfers=True, active_downloads=0)
        with patch.object(u, "call_pilot", side_effect=[state, {"items": [{}]}]) as api:
            self.assertFalse(u.request_exit("aurora", info, cancel))
            self.assertEqual([c.args[1] for c in api.call_args_list], ["state", "downloads.list"])
        with patch.object(u, "call_pilot", side_effect=[{"tabs": 5}, [{"id": 1, "count": 3}]]):
            self.assertFalse(u.request_exit("sillage", info, cancel))

    def test_dorion_waits_for_companion_without_reopening_a_closed_client(self):
        info = dict(app="dorion", installed=True, running=False, companion_running=True)
        with patch.object(u, "run", return_value=json.dumps(info)):
            state = u.status("dorion")
            self.assertTrue(state["running"])
            self.assertFalse(state["main_running"])

    def test_per_process_close_requests(self):
        cancel = threading.Event()
        for key in ("chroma", "rustapps"):
            (self.root / key).mkdir()
            info = dict(online=True, running=True, pid=42)
            with patch.object(u, "status", return_value=info):
                self.assertFalse(u.request_exit(key, dict(info, pid=None), cancel))
                self.assertFalse(u.request_exit(key, dict(info, online=False), cancel))
                self.assertTrue(u.request_exit(key, info, cancel))
            proof = json.loads((self.root / key / "close-42.json").read_bytes())
            self.assertEqual((proof["pid"], proof["app"]), (42, key))

    def test_installer_is_verified_before_exit_and_reopen(self):
        for initial in (False, True):
            with self.subTest(running=initial), tempfile.TemporaryDirectory(dir=self.root) as d:
                events = []
                plan = dict(u.release("luma", publication("luma")), app="luma", running=initial,
                            close_pid=42 if initial else 0)
                info = dict(running=initial, online=initial, pid=42 if initial else None)
                cancel = threading.Event()

                def report(*args):
                    events.append(args[0])

                def request_exit(*args):
                    events.append("exit")
                    return True

                with patch.object(u, "request", return_value=io.BytesIO(b"abc")), \
                     patch.object(u, "status", side_effect=[info, {"running": False}]), \
                     patch.object(u, "validate_installer", side_effect=lambda *a: events.append("verified")), \
                     patch.object(u, "request_exit", side_effect=request_exit) as close, \
                     patch.object(u, "install_native", side_effect=lambda *a, **kw: events.append("installed")), \
                     patch.object(u, "reopen", side_effect=lambda *a: events.append("open")), \
                     patch.object(cancel, "wait", return_value=False):
                    u.native_update(plan, Path(d), report, cancel, False)
                self.assertEqual("open" in events, initial)
                self.assertEqual("exit" in events, initial)
                if initial:
                    close.assert_called_once_with("luma", info, cancel)
                    self.assertLess(events.index("verified"), events.index("exit"))
                    self.assertLess(events.index("installed"), events.index("open"))
                self.assertEqual(events[-1], "Mise à jour installée")

    def test_cancel_during_wait_cannot_install_or_reopen(self):
        plan = dict(u.release("chroma", publication("chroma")), app="chroma", running=True, close_pid=42)
        marker = self.root / "chroma/close-42.json"
        marker.parent.mkdir()
        cancel = threading.Event()

        def report(step, *args):
            if step == "Installation à la fermeture":
                self.assertTrue(marker.exists())
                cancel.set()

        with patch.object(u, "request", return_value=io.BytesIO(b"abc")), \
             patch.object(u, "status", side_effect=[dict(running=True, online=True, pid=42), {"running": False}]), \
             patch.object(u, "validate_installer"), patch.object(u, "install_native") as install, \
             patch.object(u, "reopen") as start:
            u.native_update(plan, self.root, report, cancel, False)
        self.assertTrue(cancel.is_set())
        self.assertFalse(marker.exists())
        install.assert_not_called()
        start.assert_not_called()

    def test_invalid_installer_cannot_close_a_session(self):
        plan = dict(u.release("chroma", publication("chroma")), app="chroma", running=True, close_pid=42)
        with patch.object(u, "request", return_value=io.BytesIO(b"bad")), \
             patch.object(u, "request_exit") as close, patch.object(u, "install_native") as install, \
             self.assertRaises(RuntimeError):
            u.native_update(plan, self.root, lambda *a: None, threading.Event(), False)
        close.assert_not_called()
        install.assert_not_called()


if __name__ == "__main__":
    unittest.main()
