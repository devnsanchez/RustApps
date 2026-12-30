"""Maintenance de développement hors ligne. Ce module ne fait pas partie du worker MSI."""

import contextlib
import hashlib
import json
import os
from pathlib import Path
import re
import sys

if __name__ == "__main__":
    # La CLI utilise python -I et ne recherche aucun module dans le dossier courant.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
import updater as u


@contextlib.contextmanager
def local_package(path, sha):
    key = "rustapps"
    u.require(not u.FROZEN and not any(k in os.environ for k in (
        u.BATCH_ENV, "RUSTPILOT_UPDATE_STARTUP", "RUSTAPPS_DATA")),
        "Maintenance locale indisponible dans ce contexte.")
    u.require(path.is_absolute() and re.fullmatch(r"[A-Za-z]:", path.drive)
              and ".." not in path.parts and ":" not in str(path)[2:],
              "Chemin de MSI local requis.")
    asset = re.fullmatch(u.installer_pattern(key), path.name)
    u.require(asset and re.fullmatch(r"[0-9a-fA-F]{64}", sha),
              "Nom du MSI RustApps ou empreinte SHA-256 incorrects.")
    version = asset[1]
    sha = sha.lower()
    u.check_rustapps_release(key, version, sha)
    u.plain(path)
    u.require(path.is_file() and path.stat().st_size, "MSI local absent ou vide.")
    with u.locked(key, "after-exit.lock"), u.locked(key), u.locked_installer(path, sha):
        plan = dict(app=key, source="local-msi", native=True, before=None, version=version,
                    sha256=sha, commit=None, published="")
        yield plan, u.status(key)


def repair(path, sha, confirm=None):
    key = "rustapps"
    with local_package(path, sha) as (plan, state):
        version, sha = plan["version"], plan["sha256"]
        u.require(not state["running"] and not state["installed"] and state["online"],
                  "La réparation exige RustApps fermé, son exécutable absent et sa CLI disponible.")
        u.validate_installer(plan, path)
        plan["repair_version"] = u.rustapps_repair_version(plan)
        # L'application recalcule ce même plan sous les deux verrous. Le chemin du MSI,
        # l'empreinte, la destination et les versions font partie de la confirmation.
        preview = dict(action="updates.plan", operation="repair", app=key, source=plan["source"],
                       package=str(path), sha256=sha, target=str(u.APPS[key].target),
                       current=plan["repair_version"], version=version, closed_only=True, reopen=False)
        token = hashlib.sha256(json.dumps(preview, sort_keys=True).encode()).hexdigest()
        if confirm is None:
            return dict(preview, confirm=token)
        u.require(confirm == token, "Confirmation absente ou plan de réparation modifié.")
        os.environ["RUSTPILOT_CLOSED_ONLY"] = "1"
        reboot = u.install_native(plan, path)
        state = u.status(key)
        u.require(state["installed"] and state["online"]
                  and u.rustify_msi().installed_version(u.MSI[key]) == version,
                  "Réparation non confirmée par RustPilot et Windows Installer.")
        return dict(app=key, installed=True, version=version, source=plan["source"],
                    sha256=sha, running=state["running"], reboot_required=bool(reboot))


def installed_files():
    """Lire les versions des deux EXE sans les lancer. disk_version lit le registre pour RustApps."""
    app = u.APPS["rustapps"]
    reader = u.rustify_msi()
    current = u.registration("rustapps")
    u.require(isinstance(current, str) and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", current)
              and reader.installed_version(u.MSI["rustapps"]) == current == u.disk_version("rustapps"),
              "Version MSI de RustApps non confirmée.")
    hashes = {}
    for name in reader.rustapps_files(current).values():
        base = app.target if name in (app.exe, "rustapps-cli.exe", "self-update.ps1") else app.target / "RustPilot"
        file = base / name
        u.plain(file)
        u.require(file.is_file() and file.stat().st_size, "Installation de RustApps incomplète.")
        hashes[name] = u.digest(file)
    u.require(len(hashes) == 7 and all(hashes.values()), "Installation de RustApps modifiée.")
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    versions = u.run(shell, "-NoProfile", "-NonInteractive", "-Command",
                     "foreach ($file in $env:RP_GUI, $env:RP_CLI) { "
                     "[Diagnostics.FileVersionInfo]::GetVersionInfo($file).FileVersion }",
                     env={"RP_GUI": str(app.target / app.exe),
                          "RP_CLI": str(app.target / "rustapps-cli.exe")}).splitlines()
    u.require(len(versions) == 2 and all(v in (current, current + ".0") for v in versions),
              "Versions sur disque différentes de la version MSI de RustApps.")
    return current, hashes


def update(path, sha, confirm=None):
    key = "rustapps"
    with local_package(path, sha) as (plan, state):
        u.require(state["installed"] and state["online"], "Installation complète de RustApps requise.")
        if confirm is not None:
            u.require(not state["running"], "RustApps est ouvert. Mise à jour suspendue.")
        u.validate_installer(plan, path)
        current, hashes = installed_files()
        version = plan["version"]
        u.require(tuple(map(int, version.split("."))) > tuple(map(int, current.split("."))),
                  "La mise à jour exige une version de RustApps strictement supérieure.")
        plan.update(before=hashes["RustApps.exe"], disk_version=current)
        preview = dict(action="updates.plan", operation="update", app=key, source=plan["source"],
                       package=str(path), sha256=plan["sha256"], target=str(u.APPS[key].target),
                       current=current, disk_version=current, before=plan["before"], version=version,
                       closed_only=True, reopen=False)
        # L'accord reste valable après une fermeture normale, mais pas si un seul fichier change.
        token = hashlib.sha256(json.dumps([preview, hashes], sort_keys=True).encode()).hexdigest()
        if confirm is None:
            proof = u.scan_rustapps(plan, path)
            state = u.status(key)
            u.require(state["installed"] and state["online"] and installed_files() == (current, hashes),
                      "L’installation de RustApps a changé pendant le contrôle.")
            return dict(preview, confirm=token, running=state["running"], defender=proof["Defender"])
        u.require(confirm == token, "Confirmation absente ou plan de mise à jour modifié.")
        u.require(not u.original_busy("RustApps,rustapps-cli"), "Session RustApps ou CLI active.")
        os.environ["RUSTPILOT_CLOSED_ONLY"] = "1"
        # install_native vérifie de nouveau le MSI avec Defender, puis la fermeture et l’empreinte.
        reboot = u.install_native(plan, path)
        state = u.status(key)
        u.require(state["installed"] and state["online"] and installed_files()[0] == version,
                  "Mise à jour non confirmée par RustPilot et Windows Installer.")
        return dict(app=key, installed=True, version=version, source=plan["source"],
                    sha256=plan["sha256"], running=state["running"], reboot_required=bool(reboot))


def main(args):
    match args:
        case ["--plan-repair-msi", path, sha]:
            return repair(Path(path), sha)
        case ["--repair-msi", path, sha, confirm]:
            return repair(Path(path), sha, confirm)
        case ["--plan-update-msi", path, sha]:
            return update(Path(path), sha)
        case ["--update-msi", path, sha, confirm]:
            return update(Path(path), sha, confirm)
        case _:
            raise RuntimeError("Commande de réparation invalide.")


if __name__ == "__main__":
    try:
        print(json.dumps(main(sys.argv[1:])))
    except Exception as error:
        sys.exit(str(error))
