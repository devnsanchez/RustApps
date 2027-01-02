"""Installation des versions Windows publiées par devnsanchez. Python 3.11+."""

import argparse
import contextlib
from dataclasses import dataclass
import hashlib
import http.client
import importlib.util
import json
import os
from pathlib import Path
import re
import shutil
import socket
import stat
import subprocess
import sys
import tempfile
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import zipfile
import uuid

ROOT = Path(__file__).resolve().parents[1]
LOCAL = Path(os.environ["LOCALAPPDATA"])
PROGRAMS = LOCAL / "Programs"
FROZEN = getattr(sys, "frozen", False)
PILOT = (PROGRAMS / "RustApps/RustPilot/rustpilot.exe" if FROZEN
         else Path.home() / ".cargo/bin/rustpilot.exe")
if FROZEN:
    # Let child processes load their own DLLs, outside the unpacked runtime.
    import ctypes
    ctypes.windll.kernel32.SetDllDirectoryW(None)
    for stream in (sys.stdout, sys.stderr):
        if stream is not None:
            stream.reconfigure(encoding="utf-8")
CACHE = LOCAL / "RustPilot/Updates"
BATCH_ENV = "RUSTPILOT_BATCH_V1"


@dataclass(frozen=True)
class App:
    title: str
    repo: str
    folder: str
    target: Path
    exe: str


APPS = {
    "luma": App("RustFlix", "RustFlix", "Plex RUST", PROGRAMS / "RustFlix", "RustFlix.exe"),
    "rustmeeter": App("RustMeeter", "RustMeeter", "Voice meeter RUST", PROGRAMS / "RustMeeter", "RustMeeter.exe"),
    "chroma": App("RustCore Chroma", "RustCore-Chroma", "ChromaApps", PROGRAMS / "RustCore Chroma", "RustCoreChroma.exe"),
    "rustsynapse": App("RustSynapse", "RustSynapse", "RustSynapse", PROGRAMS / "RustSynapse", "RustSynapse.exe"),
    "rustapps": App("RustApps", "RustApps", "RustApps", PROGRAMS / "RustApps", "RustApps.exe"),
    "rustify": App("RustIfy", "RustIfy", "RustIfy", PROGRAMS / "RustIfy x64", "RustIfy.exe"),
    "rustrecord": App("RustRecord", "RustRecord", "RustRecord", PROGRAMS / "RustRecord", "RustRecord.exe"),
    "aurora": App("RustSteam", "RustSteam", "Aurora", PROGRAMS / "RustSteam", "ruststeam.exe"),
    "sillage": App("RustChrome", "RustChrome", "Navigateur RUST", PROGRAMS / "RustChrome", "RustChrome.exe"),
    "dorion": App("RustCord", "RustCord", "Dorion Client", LOCAL / "Dorion", "RustCord.exe"),
}

VERSION_TAGS = {"rustmeeter", "rustify", "rustrecord"}
REPAIR_MSI = frozenset({"luma", "rustsynapse", "aurora", "rustrecord", "rustify"})
MPV_HASH = "94fb87247732c59915cd59808bc582e843a71c22214b7b6c1e5563aa8149cef4"

# Un dossier de compilation n’est jamais la destination de Windows Installer.
MSI = {
    "luma": "E046A193-0F9F-54B1-9125-036BF59A6140",
    "chroma": "4014704B-0101-4E68-A283-F7B91861CDC1",
    "rustsynapse": "41EE7C58-C82A-5366-A125-AA63C34FB950",
    "aurora": "53A789D8-506E-56F5-9BF6-8F2FB6AEC513",
    "rustapps": "D5659D19-E1EC-4407-B0E6-CF8A8CF8FB78",
    "rustify": "CE765F48-FCF6-45F2-9634-D551586F0472",
    "rustrecord": "BB703871-0988-4D0F-B62B-BFA2F61FA3EB",
}


def installer_pattern(key):
    ver = r"(\d+\.\d+\.\d+)"
    return {
        "rustmeeter": rf"RustMeeter-{ver}-windows-x64-setup\.exe",
        "sillage": rf"RustChrome-Setup-{ver}-x64\.exe",
        "dorion": rf"RustPilot-dorion-{ver}-windows-x64-setup\.exe",
        "chroma": rf"RustPilot-chroma-{ver}-windows-x64(?:\.msi|-setup\.exe)",
        "rustapps": rf"RustApps-{ver}-x64\.msi",
        "rustify": rf"RustIfy-v{ver}-x86_64-pc-windows-msvc\.msi",
        "rustrecord": rf"RustRecord-{ver}-x64\.msi",
    }.get(key, rf"RustPilot-{key}-{ver}-windows-x64\.msi")


def chroma_bundle(key, name):
    # Le bundle installe toujours le MSI utilisateur avec son inscription HKCU.
    return key == "chroma" and name.endswith("-setup.exe") and bool(re.fullmatch(installer_pattern(key), name))


def registration(key, field=None):
    import winreg
    if key == "rustify":
        return rustify_registration(program_path(key))
    path = {
        "chroma": r"Software\RustCore\Chroma\Installer",
        "rustapps": r"Software\RustApps\Installer",
        "rustrecord": r"Software\RustRecord\Installer",
    }.get(key, "Software\\RustPilot\\Installations\\" + key)
    if key not in MSI:
        name = {"dorion": "RustCord", "rustmeeter": "RustMeeter", "sillage": "Sillage"}[key]
        path = "Software\\Microsoft\\Windows\\CurrentVersion\\Uninstall\\" + name
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as handle:
            return winreg.QueryValueEx(handle, field or ("Version" if key in MSI else "DisplayVersion"))[0]
    except FileNotFoundError:
        return None


def require(ok, message):
    if not ok:
        raise RuntimeError(message)


def local_tool(name):
    # L'assistant utilise python -I. Charger uniquement le module voisin,
    # sans inclure le répertoire courant dans le chemin de recherche.
    if FROZEN:
        if name == "update_window":
            import update_window
            return update_window
        if name == "rustify_msi":
            import rustify_msi
            return rustify_msi
        raise RuntimeError("Module non prévu.")
    spec = importlib.util.spec_from_file_location(name, ROOT / "tools" / f"{name}.py")
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def rustify_msi():
    return local_tool("rustify_msi")


RUSTIFY_UNINSTALL = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustIfy"


def rustify_registration(program, *, inspect_missing=False):
    import winreg
    app = APPS["rustify"]
    msi = rustify_msi().installed_version(MSI["rustify"])
    try:
        legacy = winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUSTIFY_UNINSTALL)
    except FileNotFoundError:
        legacy = None
    if legacy is not None:
        with legacy:
            require(not msi and program.parent == app.target.with_name("RustIfy") and program.is_file()
                    and winreg.QueryValueEx(legacy, "DisplayName")[0] == app.title
                    and Path(winreg.QueryValueEx(legacy, "InstallLocation")[0]) == program.parent,
                    "Installation locale de RustIfy incohérente. Aucune seconde copie ne sera créée.")
            return winreg.QueryValueEx(legacy, "DisplayVersion")[0]
    if msi:
        marker = program.parent / "spotifast-installer.txt"
        plain(marker)
        require(program.parent == app.target and (program.is_file() or inspect_missing) and
                ((inspect_missing and not marker.exists()) or (marker.is_file() and
                 marker.stat().st_size < 128 and marker.read_bytes().strip() == b"spotifast-installer-v1")),
                "Emplacement du MSI RustIfy non confirmé.")
    else:
        require(not program.exists(), "Installation RustIfy non enregistrée.")
    return msi


def previous_steam_path(app):
    return app.target.with_name("Aurora Multi-comptes") / "aurora.exe"


def installer_target(key, version):
    app = APPS[key]
    if key == "luma" and tuple(map(int, version.split("."))) < (0, 5, 1):
        return app.target.with_name("Luma Plex") / "Luma.exe"
    if key == "aurora" and tuple(map(int, version.split("."))) < (1, 0, 2):
        return previous_steam_path(app)
    return app.target / app.exe


def program_path(key):
    app = APPS[key]
    if key == "dorion":
        current, previous = app.target / app.exe, app.target / "Dorion.exe"
        plain(current)
        plain(previous)
        require(not (current.is_file() and previous.is_file()), "Deux clients de messagerie détectés.")
        return previous if previous.is_file() else current
    if key in ("luma", "rustmeeter"):
        current = app.target / app.exe
        previous = (installer_target("luma", "0.5.0") if key == "luma"
                    else app.target.with_name("Ondes") / app.exe)
        plain(current)
        plain(previous)
        require(not (current.is_file() and previous.is_file()),
                f"Deux installations de {app.title} détectées. Aucune modification.")
        return previous if previous.is_file() else current
    if key == "rustify":
        msi = app.target / app.exe
        legacy = app.target.with_name("RustIfy") / app.exe
        plain(msi)
        plain(legacy)
        require(not (msi.is_file() and legacy.is_file()),
                "Deux installations de RustIfy détectées. Aucune modification.")
        program = legacy if legacy.is_file() else msi
        require(not (program.parent / "spotifast-portable.txt").exists(),
                "La version portable de RustIfy doit être mise à jour séparément.")
        return program
    if key == "aurora" and not (app.target / app.exe).is_file():
        previous = previous_steam_path(app)
        if previous.is_file():
            return previous
    if key != "sillage":
        return app.target / app.exe
    # Même règle que le setup NSIS. Le dossier existant conserve le profil de
    # l'extension. Ne jamais utiliser un chemin arbitraire fourni par le registre.
    location = registration(key, "InstallLocation")
    if not location or Path(location) == app.target:
        return app.target / app.exe
    legacy = app.target.with_name("Sillage")
    require(Path(location) == legacy, "Dossier d’installation de RustChrome non reconnu.")
    if not (legacy / app.exe).is_file() and (legacy / "Sillage.exe").is_file():
        return legacy / "Sillage.exe"
    return legacy / app.exe


def obsolete_setup(key, name):
    return key == "sillage" and re.fullmatch(r"Sillage-Setup-\d+\.\d+\.\d+-x64\.exe", name)


class InstallationUncertain(RuntimeError):
    """L'installateur a démarré, mais son résultat n'est pas encore connu."""


class InstallerError(RuntimeError):
    """Diagnostic partageable. La sortie de l'installateur reste privée."""

    def __init__(self, key, code, *, windows=False, bundle=False):
        self.code = code
        self.windows = windows
        self.bundle = bundle and not windows
        self.msi = not windows and not bundle and key in MSI
        if windows:
            hints = {
                2: "Fichier introuvable. Vérifiez l’historique de protection et relancez la recherche.",
                5: "Accès refusé. Vérifiez les droits du compte et l’historique de protection.",
                32: "Un fichier est utilisé. Fermez l’application puis réessayez.",
                112: "Libérez de l’espace sur le disque puis réessayez.",
                225: "La protection Windows a bloqué un fichier. Consultez l’historique de protection.",
                226: "La protection Windows a retiré un fichier. Consultez l’historique de protection.",
            }
        elif self.msi:
            hints = {
                1603: "Échec de l’installation. Consultez les événements MsiInstaller du journal Application.",
                1618: "Une autre installation est en cours. Attendez la fin de celle-ci puis réessayez.",
                1619: "Windows ne peut pas ouvrir le MSI. Relancez la recherche.",
                1625: "La stratégie Windows interdit cette installation. Contactez votre administrateur.",
                1632: "Vérifiez l’espace libre et les droits du dossier temporaire.",
                1638: "Une autre version est déjà installée. Relancez la recherche.",
            }
        else:
            hints = {
                32: "Un fichier est utilisé. Quittez l’application et ses composants puis réessayez.",
                1638: "Une autre version est déjà installée. Relancez la recherche.",
            }
        origin = "Windows" if windows else "MSI" if self.msi else "installation"
        if not windows and key == "rustapps" and code == 1:
            origin = "mise à jour"
            hints[1] = "Vérifiez que RustApps et sa ligne de commande sont fermés, puis relancez la recherche."
        hint = hints.get(code, "Échec sans cause précise. Vérifiez l’historique de protection et recherchez une nouvelle version.")
        super().__init__(f"{APPS[key].title} · {origin} (code {code}). {hint}")


def run(*args, cwd=LOCAL if FROZEN else ROOT, timeout=90, env=None, installer=None):
    variables = {**os.environ, **(env or {})}
    variables.pop("RUSTPILOT_UPDATE_STARTUP", None)
    variables.pop(BATCH_ENV, None)
    variables.pop("RUSTPILOT_CLOSED_ONLY", None)
    if Path(args[0]).name.lower() == "powershell.exe":
        variables["PSModulePath"] = str(Path(args[0]).parent / "Modules")
    try:
        proc = subprocess.run(args, cwd=cwd, stdin=subprocess.DEVNULL, capture_output=True,
                              creationflags=subprocess.CREATE_NO_WINDOW, timeout=timeout,
                              env=variables)
    except OSError as error:
        if installer and getattr(error, "winerror", None):
            raise InstallerError(installer, error.winerror, windows=True) from None
        raise
    except subprocess.TimeoutExpired:
        if installer:
            raise InstallationUncertain("Délai d’installation dépassé. Vérifiez la version avant de réessayer.") from None
        raise
    if proc.returncode:
        if installer:
            bundle = chroma_bundle(installer, Path(args[0]).name)
            raise InstallerError(installer, proc.returncode, bundle=bundle) from None
        detail = (proc.stderr or proc.stdout).decode("utf-8", "replace").strip()
        label = f"{Path(args[0]).name} ({proc.returncode})"
        raise RuntimeError(f"{label} — {detail[-700:]}" if detail else f"{label} sans précision.")
    return proc.stdout.decode("utf-8", "replace").strip()


def plain(path):
    for part in (path, *path.parents):
        try:
            attributes = part.lstat().st_file_attributes
        except FileNotFoundError:
            continue
        require(not attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, f"Lien refusé — {part.name}")


def digest(path):
    plain(path)
    if not path.exists():
        return None
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def save(path, data):
    plain(path)
    new = path.with_name(uuid.uuid4().hex + ".tmp")
    try:
        with new.open("x", encoding="utf-8") as file:
            json.dump(data, file, ensure_ascii=False, indent=2)
        # Windows peut refuser le remplacement pendant une lecture du suivi.
        for attempt in range(6):
            try:
                os.replace(new, path)
                return
            except PermissionError:
                if attempt == 5:
                    raise
                time.sleep(0.05)
    finally:
        new.unlink(missing_ok=True)


def status(key):
    if key == "rustify":
        # Aucun connecteur ni commande de fermeture. Les deux lecteurs
        # partagent un verrou de profil, y compris dans la zone de notification.
        program = program_path(key)
        result = run(Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe",
                     "-NoProfile", "-NonInteractive", "-Command", r"""
$ErrorActionPreference = 'Stop'
$players = @(Get-Process -Name RustIfy,Spotifast -ErrorAction SilentlyContinue)
$main = $players | Where-Object { $_.Path -eq $env:RP_PLAYER } | Select-Object -First 1
@{running=($players.Count -gt 0); main_running=($null -ne $main);
  instance=@{pid=$main.Id; version=$main.FileVersionInfo.ProductVersion}} | ConvertTo-Json -Compress
""", env={"RP_PLAYER": str(program)})
        info = json.loads(result)
        require(isinstance(info.get("running"), bool) and isinstance(info.get("main_running"), bool),
                "État de RustIfy inconnu.")
        return dict(app=key, installed=program.is_file(), online=False, **info)
    info = json.loads(run(PILOT, "status", key))
    require(info.get("app") == key and isinstance(info.get("installed"), bool), "Installation RustPilot introuvable.")
    require(isinstance(info.get("running"), bool), "Impossible de vérifier si l’application est fermée.")
    info["main_running"] = info["running"]
    if key == "dorion" and info.get("companion_running"):
        info["running"] = True
    if key == "rustsynapse" and info["installed"] and not info["running"]:
        # L’aperçu AZERTY a son propre canal mais partage le même exécutable.
        run(PILOT, "list", key, "preview.status")
        preview = json.loads(run(PILOT, key, "preview.status"))
        require(isinstance(preview.get("online"), bool), "État de l’aperçu RustSynapse inconnu.")
        info["running"] = preview["online"]
    return info


def close_pid(key, info):
    """Les fermetures restent liées à l’instance reconnue lors du consentement."""
    if key == "rustrecord":
        # Le replay, les prises et les exports ne peuvent être interrompus par une mise à jour.
        return 0
    if key == "dorion":
        pid = info.get("pid") if info.get("main_running") is True and not info.get("companion_running") else info.get("companion_pid")
    elif key == "rustify":
        pid = (info.get("instance") or {}).get("pid") if info.get("main_running") else None
    elif not info.get("main_running", info.get("running")):
        return 0
    else:
        pid = (info.get("instance") or {}).get("pid") or info.get("pid")
    return pid if type(pid) is int and 0 < pid <= 0xffffffff else 0


def disk_version(key):
    if key == "rustify":
        return rustify_version(program_path(key))
    if key == "rustapps":
        import winreg
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, r"Software\RustApps\Installer") as handle:
            local = winreg.QueryValueEx(handle, "Version")[0]
    else:
        local = product_version(program_path(key))
    return local or None


def product_version(program):
    # Le chemin reste une donnée, même si le nom du dossier contient une apostrophe.
    return run(Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe",
               "-NoProfile", "-NonInteractive", "-Command",
               "(Get-Item -LiteralPath $env:RUSTPILOT_UPDATE_FILE).VersionInfo.ProductVersion",
               env={"RUSTPILOT_UPDATE_FILE": str(program)}) or None


def rustify_version(program):
    version = run(Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe",
                  "-NoProfile", "-NonInteractive", "-Command", r"""
$info = (Get-Item -LiteralPath $env:RP_PLAYER -ErrorAction Stop).VersionInfo
if ($info.ProductName -ceq 'RustIfy' -and $info.FileDescription -ceq 'RustIfy') { $info.ProductVersion }
""", env={"RP_PLAYER": str(program)})
    require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+(?:\.0)?", version), "Identité de RustIfy non confirmée.")
    return version


MAX_PACKAGE = 1024 * 1024 * 1024
MAX_FILES = 400
MAX_CONTENT = 420 * 1024 * 1024
USER_AGENT = "RustPilot-Windows-Updates/2"


class GithubDownloads(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        dest = urllib.parse.urlsplit(newurl)
        require(dest.scheme == "https" and dest.netloc in {
            "github.com", "release-assets.githubusercontent.com", "objects.githubusercontent.com",
            "github-releases.githubusercontent.com"
        }, "Redirection de téléchargement refusée.")
        redirected = super().redirect_request(req, fp, code, msg, headers, newurl)
        if redirected is not None and req.get_method() == "HEAD":
            # urllib transforme sinon le contrôle de taille en téléchargement.
            redirected.method = "HEAD"
        return redirected


def request(url, timeout=15, *, accept="application/vnd.github+json", method="GET", offset=0):
    opener = urllib.request.build_opener(GithubDownloads())
    headers = {"User-Agent": USER_AGENT, "Accept": accept}
    if offset:
        headers["Range"] = f"bytes={offset}-"
    return opener.open(urllib.request.Request(url, headers=headers, method=method), timeout=timeout)


def public_release(key):
    """Relire la publication stable sur github.com quand l'API est à court de quota."""
    def page(url):
        with request(url, accept="text/html") as response:
            data = response.read(1024 * 1024 + 1)
            require(len(data) <= 1024 * 1024, "Réponse GitHub trop volumineuse.")
            return response.geturl(), data.decode("utf-8")

    path = f"/devnsanchez/{APPS[key].repo}/releases/"
    base = "https://github.com" + path
    # Le cache du lien « latest » peut encore désigner le paquet précédent après publication.
    target, html = page(base + "latest?check=" + str(int(time.time()) // 300))
    tag = target.removeprefix(base + "tag/")
    pattern = r"v[0-9]+\.[0-9]+\.[0-9]+" if key in VERSION_TAGS else r"windows-[a-f0-9]{40}"
    require(target == base + "tag/" + tag and re.fullmatch(pattern, tag),
            "Publication GitHub inattendue.")
    dates = re.findall(r'<relative-time\b[^>]*\bdatetime="([^"]+)"', html)
    fragment = base + "expanded_assets/" + tag
    require(len(dates) == 1 and re.search(r'<include-fragment\b[^>]*\bsrc="' + re.escape(fragment) + '"', html),
            "Publication GitHub incomplète.")
    target, listing = page(fragment)
    require(target == fragment, "Origine de la liste de paquets inattendue.")
    prefix = path + "download/" + tag + "/"
    assets = []
    if key == "rustmeeter":
        names = {f"RustMeeter-{tag[1:]}-windows-x64{suffix}" for suffix in (".zip", "-setup.exe")}
    elif key == "rustify":
        names = {f"RustIfy-{tag}-x86_64-pc-windows-msvc.msi", "checksums.txt"}
    elif key == "rustrecord":
        names = {f"RustRecord-{tag[1:]}-x64.msi"}
    else:
        names = None
    for row in re.findall(r"<li\b[^>]*>(.*?)</li>", listing, re.S):
        links = re.findall(r'<a\b[^>]*\bhref="([^"]+)"', row)
        extensions = (".msi", "/checksums.txt") if key == "rustify" else (".zip", ".exe", ".msi")
        packages = [link for link in links if "/download/" in link and
                    (link.lower() if key == "chroma" else link).endswith(extensions)]
        if not packages:
            continue
        require(len(links) == 1 and packages[0].startswith(prefix), "Origine du paquet non conforme.")
        name = packages[0][len(prefix):]
        if key == "rustrecord" and name == f"RustRecord-{tag[1:]}-sources.zip":
            continue
        if names is not None:
            require(name in names, "Installateur ou paquet inattendu.")
            names.remove(name)
        else:
            require(not assets and (re.fullmatch(installer_pattern(key), name) or obsolete_setup(key, name) or
                    re.fullmatch(rf"RustPilot-{key}-[0-9]+\.[0-9]+\.[0-9]+(?:-rc[0-9]+)?-windows-x64\.zip", name)),
                    "Paquet Windows absent ou ambigu.")
        hashes = set(re.findall(r">[ \t\r\n]*(sha256:[a-f0-9]{64})[ \t\r\n]*<", row))
        require(len(hashes) == 1, "Empreinte GitHub absente ou ambiguë.")
        url = "https://github.com" + packages[0]
        with request(url, method="HEAD") as response:
            size = response.headers.get("Content-Length", "")
        require(re.fullmatch(r"[0-9]{1,10}", size), "Taille du paquet indisponible.")
        assets.append(dict(name=name, state="uploaded", browser_download_url=url,
                           size=int(size), digest=hashes.pop()))
    return dict(tag_name=tag, draft=False, prerelease=False, published_at=dates[0], assets=assets)


def latest(key, *, record_limit=True):
    # Les vérifications partagent le même quota anonyme. Mémoriser
    # uniquement son échéance, jamais une ancienne offre d'installation.
    retry = CACHE / "github-api-reset.json"
    plain(retry)
    if retry.is_file():
        try:
            with retry.open("rb") as file:
                until = int(file.read(12))
        except (OSError, ValueError):
            until = 0
        if time.time() < until <= time.time() + 3600:
            return public_release(key)
    url = f"https://api.github.com/repos/devnsanchez/{APPS[key].repo}/releases/latest"
    try:
        with request(url) as remote:
            data = remote.read(1024 * 1024 + 1)
    except urllib.error.HTTPError as error:
        error.close()
        if error.code == 404:
            return None
        if error.code == 403 and error.headers and error.headers.get("X-RateLimit-Remaining") == "0":
            reset = error.headers.get("X-RateLimit-Reset", "")
            if record_limit and re.fullmatch(r"[0-9]{10}", reset) and time.time() < int(reset) <= time.time() + 3600:
                with contextlib.suppress(OSError):
                    CACHE.mkdir(parents=True, exist_ok=True)
                    save(retry, int(reset))
            return public_release(key)
        if error.code in (403, 429):
            raise RuntimeError("GitHub limite les vérifications. Réessayez plus tard.") from error
        raise RuntimeError(f"GitHub indisponible (HTTP {error.code}).") from error
    require(len(data) <= 1024 * 1024, "Réponse GitHub trop volumineuse.")
    return json.loads(data)


WITHDRAWN_RUSTAPPS = {
    "1.2.2": "86fb4c7eb535f5ffc558ae0b270a9afa8a6c5716d292fd8c5f827b9c28f44b9e",
    "1.2.3": "a2397a69b8f57fbc6f1217020e2c15b8783b8ad629e454cc8a820fd4b538e6c7",
    "1.2.4": "f227605f6d92ebee38c9b6a57cfd20ef6ae1e359d40da20785dab3f04b3d1b50",
    "1.2.7": "4bd5c5d4880ca4fa70720e6210d6be82d61bcfd52b207e81c2b6c8f39e86d6e9",
    # Hold these target versions pending review of the installed-file alerts.
    "1.2.33": "1a00dd46f54aad34cd28ecc8c5ce94cc914f0a525b95d66f66e026caa71d1ef4",
    "1.2.34": "7160fc0c6c90cec55a354a5408f9d27ef5bc45cc77b9f1f15f21a958f8c6d3c8",
}


def check_installer_release(key, version, sha256):
    # Ces paquets échouent dans Add-Type avant la copie du client. Ne pas fermer
    # une session pour le réessayer, même si GitHub le renvoie depuis son cache.
    if key == "dorion":
        require(version not in ("7.1.5", "7.1.6") and (sha256 or "").lower() not in (
            "ed37569dbac1e8cac4dbdb7a0e90169a13cfce057fadbbe2eafc543ced17955d",
            "85556fa147008310ed797da28c3f6d02810428e2b7886c11dab9767640adf79b",
        ), "Conflit System.dll dans l’installateur RustCord. Recherchez la version 7.1.7 ou une version plus récente.")
    check_rustapps_release(key, version, sha256)


def check_rustapps_release(key, version, sha256):
    # Une ancienne offre peut subsister dans un cache après son retrait de GitHub.
    if key == "rustapps":
        require(version not in WITHDRAWN_RUSTAPPS and (sha256 or "").lower() not in WITHDRAWN_RUSTAPPS.values(),
                "Publication RustApps retirée pour vérification de sécurité. Relancez la recherche.")
        require(re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version),
                "Numéro de version RustApps incorrect.")


def rustapps_component(root, name):
    if name in ("RustApps.exe", "rustapps-cli.exe", "self-update.ps1"):
        return root / name
    return root / "RustPilot" / name


def rustapps_repair_version(plan):
    """Seul le programme de bureau peut manquer sur une installation MSI du compte."""
    require(plan["app"] == "rustapps" and plan["before"] is None and plan.get("native"),
            "Une application installée et fermée est nécessaire.")
    check_rustapps_release("rustapps", plan["version"], plan["sha256"])
    app = APPS["rustapps"]
    version = registration("rustapps")
    reader = rustify_msi()
    require(isinstance(version, str) and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version)
            and reader.installed_version(MSI["rustapps"]) == version,
            "Installation MSI de RustApps non confirmée.")
    require(tuple(map(int, plan["version"].split("."))) > tuple(map(int, version.split("."))),
            "La réparation exige une version de RustApps strictement supérieure.")
    require(digest(app.target / app.exe) is None, "L’installation de RustApps a changé.")
    # L'installation à réparer peut encore utiliser le format antérieur à la 1.2.11.
    for key, name in reader.rustapps_files(version).items():
        if key == "DesktopExe":
            continue
        path = rustapps_component(app.target, name)
        plain(path)
        require(path.is_file() and path.stat().st_size, "Autres composants RustApps absents ou vides.")
    require(not original_busy("RustApps,rustapps-cli"), "Session RustApps ou CLI active.")
    return version


def release(key, data):
    if data is None:
        return None
    app = APPS[key]
    require(data["draft"] is False and data["prerelease"] is False, "Version non stable refusée.")
    if key == "rustify" and not any(a["name"].lower().endswith(".msi") for a in data["assets"]):
        return None  # Une publication des seules sources n'est pas une offre de mise à jour.
    tag = data["tag_name"]
    if key in VERSION_TAGS:
        matched = re.fullmatch(r"v(\d+\.\d+\.\d+)", tag)
        require(matched, f"Version {app.title} invalide.")
        version = matched[1]
        pattern = re.escape(f"RustMeeter-{version}-windows-x64.zip")
        revision = tag
    else:
        matched = re.fullmatch(r"windows-([0-9a-f]{40})", tag)
        if not matched:
            return None  # Anciennes distributions manuelles, sans paquet pour RustPilot.
        revision = matched[1]
        pattern = rf"RustPilot-{key}-(\d+\.\d+\.\d+(?:-rc\d+)?)-windows-x64\.zip"
    if len(data["assets"]) == 1 and obsolete_setup(key, data["assets"][0]["name"]):
        return None  # Ancien installateur. Ne pas réintroduire l’ancien moteur.
    if key in ("chroma", "rustrecord"):
        packages = [a for a in data["assets"] if a["name"].lower().endswith((".msi", ".exe", ".zip"))
                    and not (key == "rustrecord" and a["name"] == f"RustRecord-{version}-sources.zip")]
        require(len(packages) == 1, "Installateur Windows absent ou ambigu.")
    native = [a for a in data["assets"] if re.fullmatch(installer_pattern(key), a["name"])]
    if key in ("rustify", "rustrecord") or (native and not any(a["name"].endswith(".zip") for a in data["assets"])):
        require(len(native) == 1, "Installateur Windows absent ou ambigu.")
        version = re.fullmatch(installer_pattern(key), native[0]["name"])[1]
        require(key not in VERSION_TAGS or tag == f"v{version}", "Version du programme différente du tag.")
        published = data["published_at"]
        require(re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", published), "Date GitHub absente.")
        base = f"https://github.com/devnsanchez/{app.repo}/releases/download/{tag}/"
        info = asset_info(base, native[0])
        check_installer_release(key, version, info["sha256"])
        plan = dict(commit=revision, version=version, tag=tag, published=published, native=True, **info)
        if key == "rustmeeter":
            plan["setup"] = info  # compatibilité avec le protocole de lot 1
        if key == "rustify":
            sums = [a for a in data["assets"] if a["name"] == "checksums.txt"]
            require(len(sums) == 1, "Liste des empreintes RustIfy absente ou ambiguë.")
            plan["checksums"] = asset_info(base, sums[0])
            require(plan["checksums"]["size"] <= 65536, "Liste des empreintes RustIfy trop longue.")
        return plan
    assets = [a for a in data["assets"] if re.fullmatch(pattern, a["name"])]
    require(len(assets) == 1, "Paquet Windows absent ou ambigu.")
    asset = assets[0]
    if key != "rustmeeter":
        version = re.fullmatch(pattern, asset["name"])[1]
    require(key == "aurora" or "-" not in version, "Préversion non prise en charge.")
    require(key != "aurora" or version == "1.0.0-rc8", "Une installation complète de RustSteam est nécessaire.")
    published = data["published_at"]
    require(re.fullmatch(r"\d{4}-\d\d-\d\dT\d\d:\d\d:\d\dZ", published), "Date GitHub absente.")
    base = f"https://github.com/devnsanchez/{app.repo}/releases/download/{tag}/"
    plan = dict(commit=revision, version=version, tag=tag, published=published, **asset_info(base, asset))
    if key == "rustmeeter":
        name = f"RustMeeter-{version}-windows-x64-setup.exe"
        installers = [a for a in data["assets"] if a["name"] == name]
        require(len(installers) == 1, "Installateur RustMeeter absent ou ambigu.")
        plan["setup"] = asset_info(base, installers[0])
    return plan


def asset_info(base, asset):
    url = base + asset["name"]
    require(asset["browser_download_url"] == url and asset["state"] == "uploaded",
            "Origine ou état du paquet non conforme.")
    require(type(asset["size"]) is int and 0 < asset["size"] <= MAX_PACKAGE, "Taille de paquet incorrecte.")
    sha = re.fullmatch("sha256:([a-f0-9]{64})", asset.get("digest") or "")
    require(sha, "GitHub n’a pas fourni l’empreinte SHA-256 du paquet.")
    return dict(asset=asset["name"], url=url, size=asset["size"], sha256=sha[1])


def newer(key, remote, disk, last, before):
    if not remote:
        return False
    same = last.get("sha256") == before
    if same and last.get("commit") == remote["commit"]:
        return False
    stale = last.get("published", "") >= remote["published"]
    if disk:
        local = re.match(r"^(\d+)\.(\d+)\.(\d+)", disk)
        offered = re.match(r"^(\d+)\.(\d+)\.(\d+)", remote["version"])
        if local:
            a = tuple(map(int, local.groups()))
            b = tuple(map(int, offered.groups()))
            if a >= b:
                return False
            # Après restauration, le reçu peut désigner une autre installation.
            # Exiger une progression de version prouvée avant d'ignorer sa date.
            if (stale and key in ("luma", "sillage", "chroma", "rustapps") and not same
                    and re.fullmatch(r"[a-f0-9]{64}", before or "")
                    and re.fullmatch(r"[a-f0-9]{64}", last.get("sha256") or "")
                    and re.fullmatch(r"\d+\.\d+\.\d+(?:\.0)?", disk)
                    and re.fullmatch(r"\d+\.\d+\.\d+", remote["version"])):
                return True
    return not stale


def check_record_registration(registered, disk):
    # Le MSI privé et le MSI public partagent la même installation par utilisateur.
    require(registered == rustify_msi().installed_version(MSI["rustrecord"])
            and ((disk is None and registered is None) or
                 (isinstance(registered, str) and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", registered)
                  and disk in (registered, registered + ".0"))),
            "Installation MSI de RustRecord non confirmée. Vérifiez la version et le dossier du programme.")


def fetch(key, *, owns_install_lock=False):
    app = APPS[key]
    directory = CACHE / key
    receipt = directory / "installed.json"
    plain(receipt)
    last = json.loads(receipt.read_text("utf-8")) if receipt.is_file() else {}
    info = status(key)
    if key != "rustify":
        run(PILOT, "list", key, "state")
    program = program_path(key)
    before = digest(program)
    disk = disk_version(key) if before else None
    remote = release(key, latest(key))
    native = bool(remote and remote.get("native"))
    missing = not before
    if key in ("aurora", "luma") and native and not missing and program.name == app.exe and (
            installer_target(key, remote["version"]) != program):
        # Une publication antérieure au renommage ne doit pas annuler la migration locale.
        remote, native = None, False
    if key == "rustapps" and native and missing:
        registered = registration(key)
        if registered:
            require(re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", registered) and
                    tuple(map(int, remote["version"].split("."))) > tuple(map(int, registered.split("."))),
                    "RustApps est incomplet. La réparation exige un MSI plus récent que la version enregistrée.")
    if key == "rustify" and native:
        # Le client local reste dans son dossier. Aucun transfert vers l'édition MSI.
        require(bool(registration(key)) == bool(before), "Installation RustIfy incohérente.")
    if key == "rustrecord" and native:
        require(missing or disk, "Version de RustRecord introuvable.")
        check_record_registration(registration(key), disk)
    migration = key not in ("rustify", "rustrecord") and native and not missing and (
        program.name != installer_target(key, remote["version"]).name or not registration(key))
    if not FROZEN and missing and key in ("luma", "rustsynapse", "chroma"):
        migration = (ROOT.parent / app.folder / "dist" / app.exe).is_file()
    if migration and disk and remote:
        local_version = re.match(r"(\d+)\.(\d+)\.(\d+)", disk)
        if local_version and tuple(map(int, local_version.groups())) > tuple(map(int, remote["version"].split("."))):
            raise RuntimeError("La copie locale est plus récente que l’installateur.")
    # Les anciens paquets ZIP ne doivent plus être proposés sur les installations réelles.
    if remote and not native:
        remote = None
    installed = last.get("commit") if last.get("sha256") == before else None
    return dict(app=key, repo=app.repo, before=before, pending=not owns_install_lock and waiting(key),
                pid=info.get("instance", {}).get("pid") or info.get("pid"), close_pid=close_pid(key, info),
                installed=installed, batch_protocol=1, install=missing, migration=migration,
                current=not (remote and (missing or migration or newer(key, remote, disk, last, before))), running=info["running"],
                active_version=info.get("instance", {}).get("version"), disk_version=disk,
                **(remote or {"version": None, "commit": None}))


def transient_transfer(error):
    if isinstance(error, urllib.error.HTTPError):
        error.close()
        return error.code in (408, 500, 502, 503, 504) and not (error.headers or {}).get("Retry-After")
    if isinstance(error, urllib.error.URLError):
        error = error.reason
    return isinstance(error, (TimeoutError, ConnectionError, socket.gaierror, http.client.IncompleteRead))


class TransferInterrupted(RuntimeError):
    """Seul un transfert interrompu est éligible à une reprise réseau."""


TRANSFER_TTL = 48 * 3600


def transfer_path(plan):
    require(plan["app"] in APPS and re.fullmatch(r"[a-f0-9]{64}", plan["sha256"]),
            "Référence de transfert invalide.")
    return CACHE / plan["app"] / (plan["sha256"] + ".part")


def cached_size(plan):
    """Une seule entrée par produit. Appeler avec le verrou de mise à jour du produit."""
    path = transfer_path(plan)
    plain(path)
    remaining = 0
    for candidate in path.parent.glob("*.part"):
        if not re.fullmatch(r"[a-f0-9]{64}\.part", candidate.name):
            continue
        plain(candidate)
        info = candidate.lstat()
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1, "Lien de cache refusé.")
        if (candidate == path and 0 <= time.time() - info.st_mtime <= TRANSFER_TTL and
                0 < info.st_size <= plan["size"] <= MAX_PACKAGE):
            remaining = info.st_size
        else:
            candidate.unlink()
    return remaining


@contextlib.contextmanager
def locked_transfer(path):
    """Ouvrir sans suivre le dernier lien et sans aucun partage pendant l'écriture."""
    import ctypes as c
    import msvcrt
    plain(path)
    kernel = c.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = [c.c_wchar_p, c.c_uint32, c.c_uint32, c.c_void_p, c.c_uint32, c.c_uint32, c.c_void_p]
    create.restype = c.c_void_p
    # GENERIC_READ|WRITE, OPEN_ALWAYS, FILE_FLAG_OPEN_REPARSE_POINT.
    handle = create(str(path), 0xC0000000, 0, None, 4, 0x00200000, None)
    if handle == c.c_void_p(-1).value:
        raise c.WinError(c.get_last_error())
    try:
        fd = msvcrt.open_osfhandle(handle, os.O_RDWR | os.O_BINARY)
    except Exception:
        kernel.CloseHandle(c.c_void_p(handle))
        raise
    with os.fdopen(fd, "r+b") as file:
        info = os.fstat(fd)
        require(stat.S_ISREG(info.st_mode) and info.st_nlink == 1 and
                not info.st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT, "Lien de cache refusé.")
        plain(path)
        yield file


def download(plan, path, cancel, report):
    if not isinstance(cancel, BatchControl):
        with path.open("xb") as file:
            receive(plan, file, cancel, report)
        return
    cached = transfer_path(plan)
    cancel.transfer_started = True
    keep = False
    try:
        with locked_transfer(cached) as file:
            cancel.transferring = True
            receive(plan, file, cancel, report)
            cancel.transferring = False
            cancel.checkpoint(force=True)
            # L'installateur conserve son nom canonique et ses contrôles sous verrou.
            file.seek(0)
            with path.open("xb") as target:
                shutil.copyfileobj(file, target, 1024 * 1024)
            keep = True
    except TransferInterrupted:
        keep = True
        raise
    finally:
        cancel.transferring = False
        if not keep:
            with contextlib.suppress(OSError, RuntimeError):
                plain(cached)
                cached.unlink(missing_ok=True)


def receive(plan, file, cancel, report):
    size = plan["size"]
    total, previous = 0, -1
    checksum = hashlib.sha256()
    control = cancel if isinstance(cancel, BatchControl) else None
    if control:
        while chunk := file.read(1024 * 1024):
            control.checkpoint()
            total += len(chunk)
            require(total <= size, "Taille du cache incorrecte.")
            checksum.update(chunk)
        if total:
            plan["close_pid"] = 0  # Une reprise n’emporte aucune permission de fermeture.
            report("Téléchargement", "Reprise du fichier local…", False, total, size)
            if total == size:
                require(checksum.hexdigest() == plan["sha256"], "Empreinte SHA-256 incorrecte. Cache écarté.")
                return
        control.reset_meter()
    for attempt in range(3):
        if cancel.is_set():
            return
        try:
            options = {"offset": total} if total else {}
            with request(plan["url"], 45, **options) as response:
                status_code = getattr(response, "status", 200)
                if status_code == 206:
                    require(total and response.headers.get_all("Content-Range") == [f"bytes {total}-{size-1}/{size}"],
                            "Reprise du téléchargement incohérente. Installation annulée.")
                else:
                    require(status_code == 200, "Réponse de téléchargement inattendue.")
                    if total:
                        # Le serveur peut ignorer Range et renvoyer le fichier entier.
                        file.seek(0)
                        file.truncate()
                        total, previous = 0, -1
                        checksum = hashlib.sha256()
                while not cancel.is_set():
                    chunk = response.read(control.chunk_size() if control else 256 * 1024)
                    if not chunk:
                        break
                    total += len(chunk)
                    require(total <= size, "Taille du téléchargement dépassée.")
                    checksum.update(chunk)
                    file.write(chunk)
                    if control:
                        control.account(len(chunk), size - total)
                    percent = total * 100 // size
                    if percent != previous or control:
                        message = f"{percent} %  ·  {total / 1048576:.1f} sur {size / 1048576:.1f} Mo"
                        if plan.get("native"):
                            report("Téléchargement", message, False, total, size)
                        else:
                            report("Téléchargement", message)
                        previous = percent
                if cancel.is_set():
                    return
                if total == size:
                    require(checksum.hexdigest() == plan["sha256"],
                            "Empreinte SHA-256 incorrecte. Installation annulée.")
                    return
        except (OSError, http.client.IncompleteRead) as error:
            if not transient_transfer(error) or total == size:
                raise
        if attempt == 2:
            raise TransferInterrupted("Téléchargement interrompu. Vérifiez la connexion puis réessayez.")
        report("Téléchargement", f"Connexion interrompue. Nouvelle tentative {attempt + 2} sur 3…")
        if cancel.wait(1 + 2 * attempt):
            return


def package_files(key, version):
    return {
        "rustapps": {"RustApps.exe", "rustapps-cli.exe", f"RustApps-{version}-x64.msi"},
        "rustmeeter": {"RustMeeter.exe"},
        "chroma": {"RustCoreChroma.exe", "chroma-cli.exe"},
        "luma": {"Luma.exe", "DEMARRAGE.txt"},
        "sillage": {"RustChrome.exe", "engine-release.json", "extension/manifest.json",
                    "extension/worker.js", "extension/rustpilot.js", "extension/about.js"},
        "rustsynapse": {"RustSynapse.exe"},
        "aurora": {"aurora.exe"},
        "dorion": {"MenusFR.js", "DorionBandeau.exe"},
    }[key]


def unpack(plan, archive, out):
    key = plan["app"]
    expected = package_files(key, plan["version"])
    seen = set()
    with zipfile.ZipFile(archive) as package:
        entries = package.infolist()
        require(0 < len(entries) <= MAX_FILES and sum(i.file_size for i in entries) <= MAX_CONTENT,
                "Limites du paquet Windows dépassées.")
        for item in entries:
            name = item.orig_filename
            parts = name.split("/")
            require(name == item.filename and len(name) <= 200 and all(
                part and not part.endswith((".", " ")) and
                not re.search(r'[\x00-\x1f\\:*?"<>|]', part) and
                not re.fullmatch(r"(?i)(?:con|prn|aux|nul|com\d|lpt\d)(?:\..*)?", part)
                for part in parts), "Nom de fichier non autorisé dans le paquet.")
            require(name.casefold() not in seen and not stat.S_ISLNK(item.external_attr >> 16),
                    "Doublon ou lien dans le paquet.")
            seen.add(name.casefold())
            if key == "rustmeeter" and name in {
                "Guide.md", "Patou.json", "LICENCE-SAR.txt", "LICENCES-TIERS.txt", "docs/console.png"
            }:
                continue  # Le profil de l'installation existante est toujours conservé.
            require(name in expected or (key == "sillage" and name.startswith("extension/")),
                    "Fichier inattendu dans ce paquet Windows.")
            path = out.joinpath(*parts)
            plain(path)
            path.parent.mkdir(parents=True, exist_ok=True)
            with package.open(item) as src, path.open("xb") as dest:
                shutil.copyfileobj(src, dest)
            require(path.stat().st_size == item.file_size and item.file_size > 0, "Fichier vide ou incomplet.")
            if name.endswith(".exe"):
                with path.open("rb") as binary:
                    require(binary.read(2) == b"MZ", "Programme Windows non reconnu.")
    require(all((out / name).is_file() for name in expected), "Paquet Windows incomplet.")


def files(key, source, out):
    app = APPS[key]
    base = program_path(key).parent
    if key == "dorion":
        bundle = ROOT.parent / "Dorion/dist/MenusFR.js"
        require(digest(bundle) == digest(base / app.exe), "Le module local de RustCord a été modifié.")
        helper = LOCAL / "DorionBandeau/DorionBandeau.exe"
        return {base / app.exe: out / app.exe, bundle: out / app.exe, helper: out / helper.name}
    require(key not in ("rustapps", "rustrecord"), f"{app.title} utilise son MSI.")
    result = {base / app.exe: out / app.exe}
    if key == "luma":
        require(base != app.target, "RustFlix utilise son MSI.")
        result = {base / "Luma.exe": out / "Luma.exe"}
        require(digest(base / "moteur/libmpv-2.dll") ==
                "94fb87247732c59915cd59808bc582e843a71c22214b7b6c1e5563aa8149cef4",
                "Moteur de lecture de RustFlix incompatible.")
        result[base / "DEMARRAGE.txt"] = out / "DEMARRAGE.txt"
    elif key == "chroma":
        result[base / "chroma-cli.exe"] = out / "chroma-cli.exe"
    elif key == "sillage":
        tag = json.loads((source / "engine-release.json").read_text("utf-8-sig"))["tag"]
        match = re.fullmatch(r"v(\d+\.\d+\.\d+\.\d+)-r\d+", tag)
        engine = base / "engine/Chrome-bin"
        require(match and (base / app.exe).is_file() and (engine / app.exe).is_file()
                and (engine / match[1] / "chrome.dll").is_file(),
                "Cette version nécessite l’installateur complet de RustChrome.")
        for path in (source / "extension").rglob("*"):
            if path.is_file():
                result[base / path.relative_to(source)] = path
        require(base / "extension/manifest.json" in result, "Extension RustChrome incomplète.")
    elif key == "aurora":
        require(base == previous_steam_path(app).parent, "RustSteam utilise son MSI.")
        result = {previous_steam_path(app): out / "aurora.exe"}
        for name in ("aurora-html-helper.exe", "SDL3.dll", "steamclient.dll", "steamclient32.dll", "steamhost.exe"):
            require((base / name).is_file(), "Composants de la version RustSteam incomplets.")
    elif key == "rustmeeter":
        require((base / "Patou.json").is_file(), "Profil de démarrage RustMeeter absent.")
    return result


def replace(target, source, before, after):
    require(digest(target) == before, f"Changement concurrent détecté — {target.name}")
    if after is None:
        target.unlink()
        return
    target.parent.mkdir(parents=True, exist_ok=True)
    temp = target.with_name(uuid.uuid4().hex + ".new")
    try:
        with temp.open("xb") as output, source.open("rb") as stream:
            shutil.copyfileobj(stream, output)
        require(digest(temp) == after and digest(target) == before, "Fichier modifié pendant la copie.")
        try:
            os.replace(temp, target)
        except PermissionError:
            # Le compagnon du bandeau peut rester actif après la fermeture de Dorion.
            if target != LOCAL / "DorionBandeau/DorionBandeau.exe" or not before:
                raise
            held = target.with_suffix(f".{uuid.uuid4().hex}.retired")
            target.rename(held)
            try:
                temp.rename(target)
            except Exception:
                held.rename(target)
                raise
    finally:
        temp.unlink(missing_ok=True)


def transaction(mapping, backup, guard, *, verify=None):
    """Conserver les originaux avant toute écriture et annuler un lot incomplet."""
    plain(backup)
    backup.mkdir(parents=True)
    actions = []
    for dest, src in mapping.items():
        old, new = digest(dest), digest(src)
        require(new and src.stat().st_size, f"Fichier manquant ou vide — {src.name}")
        if old == new:
            continue
        bak = backup / f"{len(actions)}.bak"
        if old:
            shutil.copyfile(dest, bak)
            require(digest(bak) == old, "Sauvegarde non conforme.")
        actions.append((dest, src, old, new, bak))
    save(backup / "manifest.json", [
        dict(file=str(dest), before=old, after=new, backup=bak.name)
        for dest, _, old, new, bak in actions
    ])
    done = []
    guard()
    try:
        for dest, src, old, new, bak in actions:
            replace(dest, src, old, new)
            done.append((dest, old, new, bak))
            require(digest(dest) == new, f"Copie non conforme — {dest.name}")
        if verify:
            verify()
        (backup / "completed").touch()
    except Exception as exc:
        failures = []
        for dest, old, new, bak in reversed(done):
            try:
                replace(dest, bak, new, old)
                require(digest(dest) == old, "Restauration incomplète.")
            except Exception:
                failures.append(dest.name)
        if failures:
            raise RuntimeError(f"Vérifiez {', '.join(failures)}. Sauvegarde dans {backup}") from exc
        raise


def remember(plan, *, expected=None):
    key = plan["app"]
    sha = digest(program_path(key))
    require(sha, "Fichier installé introuvable.")
    require(expected is None or sha == expected,
            "Programme modifié après le contrôle. Réouverture annulée.")
    receipt = dict(commit=plan["commit"], version=plan["version"], sha256=sha,
                   published=plan["published"], asset_sha256=plan["sha256"], startup_hook=True)
    if "job" in plan:
        receipt["job"] = plan["job"]
        program = program_path(key)
        receipt["components"] = {name: digest(file) for name, file in
                                 components(key, program, plan["version"]).items() if file != program}
    if plan.get("source") == "local-msi":
        receipt.update(source="local-msi", commit=None, published="")
    save(CACHE / key / "installed.json", receipt)


def approved_unsigned_update(plan, path, proof, previous):
    """Relier la permission du catalogue MSI au tag public exact et au fichier sous verrou."""
    revision = proof.get("ApprovedRevision")
    version = plan["version"]
    name = f"RustApps-{version}-x64.msi"
    tag = f"windows-{revision}"
    catalogue = (proof.get("SignedCatalogue") == "v1" and FROZEN
                 and re.fullmatch(r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}", version)
                 and tuple(map(int, version.split("."))) > (1, 2, 39)
                 and trusted_self_worker()
                 and (previous is None or previous.get("SignedCatalogue") == "v1"))
    return ((catalogue or ("SignedCatalogue" not in proof
                           and re.fullmatch(r"1\.2\.(?:1[5-9]|2[0-9]|3[0-8])", version)))
            and version not in WITHDRAWN_RUSTAPPS
            and plan.get("sha256") not in WITHDRAWN_RUSTAPPS.values()
            and isinstance(revision, str) and re.fullmatch(r"[a-f0-9]{40}", revision)
            and proof.get("Authenticode") == "NotSigned" and "SignerSHA256" not in proof
            and plan.get("app") == "rustapps" and plan.get("repo") == "RustApps"
            and plan.get("native") is True and not plan.get("source")
            and plan.get("commit") == revision and plan.get("tag") == tag
            and plan.get("asset") == path.name == name and plan.get("size") == path.stat().st_size
            and plan.get("url") == f"https://github.com/devnsanchez/RustApps/releases/download/{tag}/{name}"
            and (previous is None or (previous.get("Authenticode") == "NotSigned"
                                      and previous.get("ApprovedRevision") == revision)))


def scan_rustapps(plan, path, previous=None):
    """Analyse hors installation. Le verrou du MSI reste détenu par l'appelant."""
    check_rustapps_release("rustapps", plan["version"], plan["sha256"])
    require(plan["app"] == "rustapps" and digest(path) == plan["sha256"],
            "MSI RustApps différent du plan approuvé.")
    try:
        reader = rustify_msi()
        tools = Path(sys._MEIPASS) if FROZEN else ROOT / "tools"
        script = tools / "Test-RustAppsPackage.ps1"
        plain(script)
        # Chemins et noms locaux fixés par le pilote. Aucun code du MSI n'est exécuté.
        with tempfile.TemporaryDirectory(prefix="RustApps-Defender-") as temp:
            files = reader.extract_rustapps(path, Path(temp), plan["version"])
            expected = {name: digest(file) for name, file in files.items()}
            require(len(expected) == 7 and set(expected) == set(reader.rustapps_files(plan["version"]).values())
                    and all(expected.values()), "Extraction incomplète.")
            shell = system_powershell()
            history = ("-PreviousEvent", str(previous["FirstEvent"]),
                       "-PreviousTime", str(previous["FirstTime"])) if previous else ()
            proof = json.loads(run(shell, "-NoProfile", "-NonInteractive", "-File", script,
                                   "-Update", "-Msi", path, "-Extracted", temp,
                                   "-Version", plan["version"], "-Sha256", plan["sha256"], *history, timeout=180))
            require(isinstance(proof, dict), "Preuve de contrôle absente.")
            if proof.get("Authenticode") == "NotSigned":
                require(approved_unsigned_update(plan, path, proof, previous),
                        "MSI sans autorisation de transition.")
            elif tuple(map(int, plan["version"].split("."))) > (1, 2, 10):
                require(proof["Authenticode"] == "OK" and re.fullmatch(r"[a-f0-9]{64}", proof["SignerSHA256"])
                        and (previous is None or (previous["Authenticode"] == "OK"
                                                  and previous["SignerSHA256"] == proof["SignerSHA256"])),
                        "Signature Authenticode de RustApps non confirmée.")
            require(proof["Defender"] == "OK" and proof["Product"] == "RustApps"
                    and proof["Version"] == plan["version"] and proof["SHA256"] == plan["sha256"]
                    and proof["PayloadFiles"] == 7 and proof["Hashes"] == expected
                    and proof["EngineVersion"] and proof["SignatureVersion"]
                    and proof["FirstEvent"] > 0 and proof["FirstTime"] > 0
                    and (not previous or previous["Hashes"] == expected)
                    and all(digest(files[k]) == v for k, v in expected.items())
                    and digest(path) == plan["sha256"], "Contrôle Defender incomplet.")
            return proof
    except (OSError, RuntimeError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as exc:
        # Les erreurs natives peuvent contenir des chemins privés.
        for code, reason in {
            "RUSTAPPS_DEFENDER_ALLOW": "Defender autorise une menace déjà signalée sur RustApps. Vérifiez les menaces autorisées dans Sécurité Windows.",
            "RUSTAPPS_DEFENDER_POLICY": "Impossible de vérifier les paramètres de protection de Microsoft Defender.",
            "RUSTAPPS_DEFENDER_DESTINATION": "L’historique Defender contient une alerte sur le dossier RustApps. Consultez l’historique de protection.",
            "RUSTAPPS_DEFENDER_PACKAGE": "Defender a signalé cet installateur ou un de ses composants. Ne l’exécutez pas.",
            "RUSTAPPS_CATALOGUE": "Le catalogue signé ne confirme pas cette version de RustApps. Relancez la recherche plus tard.",
        }.items():
            if code in str(exc):
                raise RuntimeError(f"Mise à jour RustApps suspendue. {reason}") from None
        raise RuntimeError("Mise à jour RustApps suspendue. La signature Authenticode ou le contrôle "
                           "Microsoft Defender n’a pas pu être validé. Consultez l’historique de protection.") from exc


def match_rustapps_installation(proof):
    root = APPS["rustapps"].target
    require(proof["Hashes"].keys() == set(rustify_msi().rustapps_files(proof["Version"]).values()),
            "Inventaire de la preuve RustApps incohérent. Réouverture annulée.")
    for name, sha in proof["Hashes"].items():
        require(digest(rustapps_component(root, name)) == sha,
                "Fichier installé absent ou différent du contrôle Defender. Réouverture annulée.")


def verify_installed_rustapps(plan, path, proof):
    """Relier l'analyse du dossier installé à la dernière preuve obtenue sous verrou."""
    try:
        require(proof["Defender"] == "OK" and proof["Product"] == "RustApps" and plan["app"] == "rustapps"
                and proof["Version"] == plan["version"] and proof["PayloadFiles"] == 7
                and isinstance(proof["Hashes"], dict) and len(proof["Hashes"]) == 7
                and proof["SHA256"] == plan["sha256"] == digest(path)
                and type(proof["FirstEvent"]) is int and proof["FirstEvent"] > 0
                and type(proof["FirstTime"]) is int and proof["FirstTime"] > 0
                and proof["EngineVersion"] and proof["SignatureVersion"],
                "Preuve précédente incomplète.")
        match_rustapps_installation(proof)
        tools = Path(sys._MEIPASS) if FROZEN else ROOT / "tools"
        script = tools / "Test-RustAppsPackage.ps1"
        plain(script)
        result = json.loads(run(system_powershell(), "-NoProfile", "-NonInteractive", "-File", script,
                                "-VerifyInstalled", "-Msi", path, "-Version", plan["version"],
                                "-Sha256", plan["sha256"], "-PreviousEvent", str(proof["FirstEvent"]),
                                "-PreviousTime", str(proof["FirstTime"]), timeout=180))
        require(isinstance(result, dict)
                and all(result[name] == proof[name] for name in (
                    "Defender", "Product", "Version", "SHA256", "EngineVersion", "SignatureVersion"))
                and result["PreviousEvent"] == proof["FirstEvent"]
                and result["PreviousTime"] == proof["FirstTime"]
                and result["InstalledHashes"] == proof["Hashes"]
                and digest(path) == plan["sha256"], "Contrôle après installation incomplet.")
        match_rustapps_installation(proof)
    except (OSError, RuntimeError, ValueError, KeyError, TypeError, subprocess.SubprocessError) as exc:
        raise RuntimeError("Après installation, le contrôle d’intégrité ou l’analyse Microsoft Defender a échoué. "
                           "Réouverture annulée. Consultez l’historique de protection.") from exc


def verify_rustapps_file(path, sha):
    # Mode de lecture seule pour le script de mise à jour autonome.
    match = re.fullmatch(installer_pattern("rustapps"), path.name)
    require(path.is_absolute() and match and re.fullmatch(r"[a-fA-F0-9]{64}", sha),
            "Paquet RustApps ou empreinte incorrects.")
    plan = dict(app="rustapps", version=match[1], sha256=sha.lower())
    with locked_installer(path, plan["sha256"]):
        validate_installer(plan, path)
        return scan_rustapps(plan, path)


def rustapps_msi(path, apply=False):
    script = APPS["rustapps"].target / "self-update.ps1"
    sha = digest(path)
    require(sha, "MSI introuvable.")
    # Windows PowerShell 5.1 ne reçoit pas les commutateurs booléens par -File.
    command = "& $env:RP_INSTALLER -Package $env:RP_MSI -Sha256 $env:RP_EXPECTED"
    if apply:
        # Le script MSI renvoie un objet en cas de succès et lève une
        # exception avec le code de msiexec en cas d'échec.
        command = "try { $r = " + command + r""" -Apply -Silent -Confirm:$false
if (!$r.Applique) { exit 1 }
if ($r.RedemarrageRequis) { exit 3010 }
} catch {
    if ($_.Exception.Message -match '^Windows Installer a renvoy.{1,2} le code ([0-9]{1,5})\.$') {
        exit ([int]$Matches[1])
    }
    exit 1
}"""
    return run(Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe",
               "-NoProfile", "-NonInteractive", "-Command", command, timeout=600,
               installer="rustapps" if apply else None,
               env={"RP_INSTALLER": str(script), "RP_MSI": str(path), "RP_EXPECTED": sha})


def meter_registration():
    import winreg
    target = program_path("rustmeeter").parent
    key = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\RustMeeter"
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, key) as handle:
        require(Path(winreg.QueryValueEx(handle, "InstallLocation")[0]) == target and
                (target / "Uninstall-RustMeeter.exe").is_file(), "Installation RustMeeter non reconnue.")
        return winreg.QueryValueEx(handle, "DisplayVersion")[0]


def install_meter(plan, out, guard):
    # L’installation native contrôle aussi la version inscrite par NSIS.
    # Un simple remplacement de RustMeeter.exe empêcherait sa prochaine mise à jour.
    app = APPS["rustmeeter"]
    require(meter_registration() == plan["disk_version"], "Installation Windows de RustMeeter incohérente.")
    setup = out / (plan["asset"] if plan.get("native") else "setup.exe")
    expected = digest(out / app.exe)
    backup = LOCAL / "RustMeeter/Sauvegardes" / ("RustPilot-" + uuid.uuid4().hex)
    plain(backup)
    backup.mkdir(parents=True)
    saved = {}
    program = program_path("rustmeeter")
    for path in [program, *program.parent.glob("*.json")]:
        sha = digest(path)
        shutil.copyfile(path, backup / path.name)
        require(sha and digest(backup / path.name) == sha, "Sauvegarde RustMeeter incomplète.")
        saved[path] = sha
    guard()
    require(all(digest(p) == sha for p, sha in saved.items()), "Le mix ou les réglages ont changé.")
    require((expected or plan.get("native")) and digest(setup) == plan["setup"]["sha256"], "Installateur RustMeeter modifié.")
    try:
        run(setup, "/S", cwd=out, timeout=600, installer="rustmeeter")
        require(meter_registration() == plan["version"] and
                program_path("rustmeeter") == program and
                (digest(program) == expected if expected else disk_version("rustmeeter") == plan["version"]),
                "La version installée diffère de la version publiée.")
        require(all(digest(p) == sha for p, sha in saved.items() if p.suffix.lower() == ".json"),
                "Les réglages ont changé pendant l’installation.")
    except InstallerError:
        raise
    except Exception as error:
        raise RuntimeError(f"{error} · Sauvegarde RustMeeter conservée.") from error


def install(plan, source, out):
    key = plan["app"]
    app = APPS[key]

    def guard():
        require(not status(key)["running"], "L’application est ouverte. Quittez-la normalement.")
        require(digest(program_path(key)) == plan["before"], "L’installation a changé. Relancez la recherche.")

    guard()
    require(disk_version(key) == plan["disk_version"], "La version installée a changé.")
    require(key != "rustapps", "RustApps exige un MSI natif contrôlé par Microsoft Defender.")
    if key == "rustmeeter":
        install_meter(plan, out, guard)
    else:
        backup = ROOT / "backup/updates" / key / (time.strftime("%Y%m%d-%H%M%S-") + uuid.uuid4().hex[:8])
        transaction(files(key, source, out), backup, guard)
    remember(plan)


class Busy(RuntimeError):
    pass


@contextlib.contextmanager
def locked(key, name="update.lock", *, timeout=0):
    import msvcrt
    folder = CACHE / key
    plain(folder)
    folder.mkdir(exist_ok=True, parents=True)
    plain(folder / name)
    with (folder / name).open("a+b") as lock:
        lock.seek(0)
        deadline = time.monotonic() + timeout
        while True:
            try:
                msvcrt.locking(lock.fileno(), msvcrt.LK_NBLCK, 1)
                break
            except OSError as exc:
                if time.monotonic() >= deadline:
                    raise Busy("Une vérification ou installation est déjà en cours.") from exc
                time.sleep(0.25)
        try:
            yield
        finally:
            lock.seek(0)
            msvcrt.locking(lock.fileno(), msvcrt.LK_UNLCK, 1)


def waiting(key):
    try:
        with locked(key, "after-exit.lock"):
            return False
    except Busy:
        return True


def batch_request(key, raw):
    """Un clic vaut uniquement pour le paquet et le fichier local affichés."""
    def fields(pairs):
        require(len(dict(pairs)) == len(pairs), "Champ dupliqué dans le lot.")
        return dict(pairs)

    require(len(raw) <= 1024, "Demande de mise à jour trop longue.")
    data = json.loads(raw, object_pairs_hook=fields)
    require(isinstance(data, dict) and set(data) - {"close_pid", "limit_kib", "repair", "repair_snapshot"} == {
        "app", "job", "before", "commit", "sha256", "setup_sha256"
    } and all(type(value) is str for value in data.values()), "Champs du lot invalides.")
    if "repair" in data or "repair_snapshot" in data:
        require(key in REPAIR_MSI and data.get("repair") == "1" and data.get("close_pid") == "0"
                and re.fullmatch(r"[a-f0-9]{64}", data.get("repair_snapshot", "")),
                "Confirmation de réparation incomplète.")
    if "limit_kib" in data:
        require(re.fullmatch(r"0|[1-9][0-9]{0,6}", data["limit_kib"]) and int(data["limit_kib"]) <= 1048576,
                "Débit de téléchargement invalide.")
    if "close_pid" in data:
        require(re.fullmatch(r"0|[1-9][0-9]{0,9}", data["close_pid"])
                and int(data["close_pid"]) <= 0xffffffff, "Identifiant de processus invalide.")
    require(key in APPS and data["app"] == key, "Application du lot différente.")
    version = r"v[0-9]+\.[0-9]+\.[0-9]+" if key in VERSION_TAGS else r"[a-f0-9]{40}"
    require(re.fullmatch(r"[a-f0-9]{32}", data["job"]) and re.fullmatch(version, data["commit"]),
            "Identifiant du lot ou révision invalide.")
    digests = ["before", "sha256"]
    if key == "rustmeeter":
        digests.append("setup_sha256")
    else:
        require(not data["setup_sha256"], "Installateur indépendant non autorisé.")
    require(all(re.fullmatch(r"[a-f0-9]{64}", data[field]) for field in digests),
            "Empreinte du lot invalide.")
    return data


def confirmed_batch(intent):
    # L'appelant détient les verrous d'installation. Le manifeste local et
    # la publication sont relus ici, aucun chemin ni URL ne vient du client.
    if intent.get("repair") == "1":
        plan = repair_plan(intent["app"], owns_install_lock=True)
        require(plan["repair_snapshot"] == intent["repair_snapshot"] and intent.get("close_pid") == "0",
                "L’installation a changé depuis le diagnostic. Refaites le contrôle.")
        if plan["before"] == "0" * 64:
            plan["before"] = None
    else:
        plan = fetch(intent["app"], owns_install_lock=True)
    require((plan["before"] or "0" * 64) == intent["before"], "L’installation a changé. Relancez la recherche.")
    if os.environ.get("RUSTPILOT_CLOSED_ONLY") == "1":
        require(not plan.get("running"), "Session ouverte. Installation non démarrée.")
    require(not plan["current"] and not plan["pending"], "Aucune mise à jour à installer.")
    require(all(plan.get(field) == intent[field] for field in ("app", "commit", "sha256"))
            and plan.get("setup", {}).get("sha256", "") == intent["setup_sha256"],
            "La publication a changé. Relancez la recherche.")
    # Une bibliothèque récente peut restreindre le PID vu pendant le contrôle.
    # Elle ne peut jamais substituer une autre cible à celle du pilote.
    if "close_pid" in intent and (intent["close_pid"] == "0" or plan.get("close_pid") != int(intent["close_pid"])):
        plan["close_pid"] = 0
    plan["job"] = intent["job"]
    return plan


def call_pilot(key, action, *options, expected_pid=None):
    run(PILOT, "list", key, action)
    guard = {"RUSTPILOT_EXIT_PID": str(expected_pid)} if expected_pid is not None else {}
    return json.loads(run(PILOT, key, action, *options, env=guard))


FILE_EXIT = {"rustapps", "chroma", "dorion", "rustify"}


def request_exit(key, info, cancel, *, expires=None):
    """Le canal de chaque application conserve le dernier mot sur sa fermeture."""
    pid = close_pid(key, info)
    if not pid or cancel.is_set():
        return False
    if key in FILE_EXIT:
        if key == "dorion":
            if info.get("main_running") is not False and (info.get("companion_running") or not info.get("pid")):
                return False
        elif key != "rustify" and not info.get("online"):
            return False
        save(CACHE / key / f"close-{pid}.json", dict(app=key, pid=pid, updated=int(time.time())))
        return True
    # L'extension actuelle ne peut pas garantir qu'un formulaire est enregistré.
    if not info.get("online") or key == "sillage":
        return False
    state = call_pilot(key, "state")
    command = ("app.quit",)
    if key == "aurora":
        transfers = call_pilot(key, "downloads.list")
        if (state.get("busy", True) or state.get("playing") or state.get("launching")
                or state.get("has_transfers", True) or state.get("active_downloads") != 0
                or any(transfers.get(name) for name in ("queue", "moving", "backing_up", "restoring"))):
            return False
    elif key == "rustmeeter":
        if (any(state.get(field) is not False for field in ("running", "dirty", "audio_pending"))
                or state.get("autosave_error")):
            return False
        command = ("quit", "confirm=true")
    elif key == "rustsynapse":
        if (any(state.get(field) is not False for field in
                ("waiting", "dirty", "dialog", "analog_active", "measuring", "streaming", "indicator"))
                or call_pilot(key, "preview.status").get("online") is not False):
            return False
        command = ("app.quit", "confirm=true")
    elif key == "luma":
        if (any(state.get(field) is not False for field in ("busy", "editing", "loading"))
                or any(state.get(field) for field in ("playing", "gridEditing", "checkingDownloads",
                                                       "transfer", "transfers", "queued"))):
            return False
    else:
        return False
    # Les lectures précédentes peuvent avoir pris plusieurs secondes.
    live = status(key)
    if not live.get("online") or close_pid(key, live) != pid or cancel.is_set():
        return False
    require(expires is None or time.monotonic() < expires, "Confirmation expirée. Réessayez.")
    call_pilot(key, *command, expected_pid=pid)
    return True


def stop_browser(pid, expires):
    """Only for an explicit stop. An update must always wait for manual browser exit."""
    state = call_pilot("sillage", "state")
    windows = call_pilot("sillage", "windows.list")
    require(isinstance(windows, list) and windows and all(
        isinstance(window, dict) and type(window.get("count")) is int and window["count"] > 0
        for window in windows), "Aucune fenêtre normale disponible. Vérifiez RustChrome.")
    count = sum(window["count"] for window in windows)
    live = status("sillage")
    require(live.get("online") and close_pid("sillage", live) == pid
            and type(state.get("tabs")) is int and count == state["tabs"],
            "La session ou les onglets ont changé. Vérifiez RustChrome.")
    # The extension also checks the count and sync state, and excludes private windows.
    require(time.monotonic() < expires, "Confirmation expirée. Réessayez.")
    call_pilot("sillage", "app.quit", f"tabs={count}", "confirm=true", expected_pid=pid)


def stop_session(key, pid):
    """One bounded, interactive request. Never install, retry a quit or reopen."""
    require(key in APPS and key not in ("rustapps", "rustrecord") and type(pid) is int
            and 0 < pid <= 0xffffffff, "Fermeture non prise en charge.")
    require(BATCH_ENV not in os.environ and not os.environ.get("RUSTPILOT_UPDATE_STARTUP")
            and not os.environ.get("RUSTPILOT_CLOSED_ONLY"), "Demande non compatible.")
    expires = time.monotonic() + 15
    with locked(key, "after-exit.lock"), locked(key):
        live = status(key)
        if not live["running"]:
            return dict(app=key, running=False, alreadyStopped=True)
        require(live["installed"] and live.get("main_running") is True
                and not live.get("companion_running") and close_pid(key, live) == pid,
                "La session a changé ou un partage est actif. Fermeture annulée.")
        note = {
            "aurora": "Terminez vos jeux, transferts et sauvegardes dans RustSteam.",
            "luma": "Terminez la lecture, les modifications et les transferts dans RustFlix.",
            "rustmeeter": "Arrêtez le mix et enregistrez vos modifications dans RustMeeter.",
            "rustsynapse": "Terminez vos modifications et fermez l’aperçu dans RustSynapse.",
            "dorion": "Terminez votre appel ou partage, puis quittez RustCord.",
            "rustify": "Terminez votre écoute puis quittez RustIfy.",
            "chroma": "Terminez les opérations matérielles puis quittez RustCore Chroma.",
            "sillage": "Vérifiez les fenêtres et les enregistrements en attente dans RustChrome.",
        }[key]
        marker = None
        try:
            require(time.monotonic() < expires, "Confirmation expirée. Réessayez.")
            if key == "sillage":
                require(live.get("online"), note)
                stop_browser(pid, expires)
            else:
                require(request_exit(key, live, threading.Event(), expires=expires), note)
                if key in FILE_EXIT:
                    marker = CACHE / key / f"close-{pid}.json"
            deadline = time.monotonic() + 8
            while time.monotonic() < deadline:
                time.sleep(0.35 if marker is not None else 0.2)
                after = status(key)
                if not after["running"]:
                    return dict(app=key, running=False, alreadyStopped=False)
                require(close_pid(key, after) in (0, pid), "Une autre session est ouverte.")
            raise RuntimeError(f"Fermeture non confirmée. {note}")
        finally:
            if marker is not None:
                plain(marker)
                marker.unlink(missing_ok=True)


def waiting_note(key, info, eligible, requested, delayed=False):
    if key == "dorion":
        if info.get("main_running"):
            return "Quittez RustCord après votre appel."
        return "Fermeture du compagnon de partage…" if requested and not delayed else "Quittez le compagnon de partage."
    if key == "rustify":
        return "Terminez votre écoute puis quittez le lecteur si nécessaire."
    if key == "rustrecord":
        return "Terminez vos enregistrements et vos exports, puis choisissez Quitter dans RustRecord."
    if key == "rustsynapse" and not info.get("main_running", True):
        return "Fermez l’aperçu AZERTY."
    if key == "sillage":
        return "Enregistrez votre travail puis quittez le navigateur."
    if not eligible:
        return "L’installation reprendra lorsque vous quitterez l’application."
    if delayed:
        return "Fermeture en attente. Enregistrez votre travail ou quittez l’application."
    if requested:
        return "Fermeture en cours…"
    return {
        "rustmeeter": "Arrêtez le mix et enregistrez vos réglages.",
        "rustsynapse": "Terminez vos modifications et fermez l’aperçu AZERTY.",
    }.get(key, "Fermeture automatique dès la fin de l’activité.")


def wait_for_exit(plan, report, cancel, batch):
    """Attendre sans toucher aux sessions ouvertes ou remplacées après l'accord."""
    key = plan["app"]
    pid = plan.get("close_pid", 0) if plan["running"] else 0
    if key == "rustrecord" or chroma_bundle(key, plan.get("asset", "")):
        pid = 0  # Attendre la fermeture manuelle, sans envoyer de demande de fermeture.
    info = status(key)
    if os.environ.get("RUSTPILOT_CLOSED_ONLY") == "1":
        require(not info["running"], "Session ouverte. Installation annulée.")
    # Chromium asks before abandoning a form. Reopen after normal exit, never discard a tab.
    reopen_browser = key == "sillage" and plan["running"] and pid and close_pid(key, info) == pid
    reopen_client = key == "dorion" and info.get("main_running") and not info.get("companion_running")
    requested = False
    sent_at = None
    marker = None
    retry = heartbeat = 0
    previous = None
    try:
        while info["running"] and not cancel.is_set():
            # Un PID différent invalide définitivement la demande, même si
            # la première instance réapparaît après un démarrage concurrent.
            current = close_pid(key, info)
            if current and current != pid:
                pid = 0
                if marker is not None:
                    plain(marker)
                    marker.unlink(missing_ok=True)
                    marker = None
            eligible = bool(pid and current == pid)
            now = time.monotonic()
            if eligible and key != "sillage" and now >= retry and (not requested or key in FILE_EXIT):
                with contextlib.suppress(RuntimeError, OSError, ValueError, KeyError, TypeError, subprocess.SubprocessError):
                    requested = request_exit(key, info, cancel)
                    if requested and sent_at is None:
                        sent_at = now
                    if requested and key in FILE_EXIT:
                        marker = CACHE / key / f"close-{pid}.json"
                # Les marqueurs de fermeture expirent après 30 secondes.
                retry = time.monotonic() + (20 if requested else 6)
            note = waiting_note(key, info, eligible, requested and eligible,
                                delayed=sent_at is not None and now - sent_at >= 30)
            if note != previous or (batch and now >= heartbeat):
                if isinstance(cancel, BatchControl):
                    cancel.natural_wait = not pid and not requested
                report("Installation à la fermeture", note)
                previous = note
                heartbeat = now + 20
            if cancel.wait(2):
                return False
            info = status(key)
        return bool(pid and (reopen_browser or (requested and (key != "dorion" or reopen_client))))
    finally:
        if marker is not None:
            with contextlib.suppress(OSError, RuntimeError):
                plain(marker)
                marker.unlink(missing_ok=True)


@contextlib.contextmanager
def locked_installer(path, expected):
    # Garde le fichier téléchargé ouvert sans partage d'écriture ou de suppression.
    import ctypes
    from ctypes import wintypes
    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    create = kernel.CreateFileW
    create.argtypes = [wintypes.LPCWSTR, wintypes.DWORD, wintypes.DWORD, wintypes.LPVOID,
                       wintypes.DWORD, wintypes.DWORD, wintypes.HANDLE]
    create.restype = wintypes.HANDLE
    kernel.CloseHandle.argtypes = [wintypes.HANDLE]
    handle = create(str(path), 0x80000000, 1, None, 3, 0x80, None)
    if handle == wintypes.HANDLE(-1).value:
        raise ctypes.WinError(ctypes.get_last_error())
    try:
        require(digest(path) == expected, "Installateur modifié. Installation annulée.")
        yield
    finally:
        kernel.CloseHandle(handle)


# Pour les distributions signées, le certificat de l’assistant reste
# la référence. La liste transitoire ci-dessous ne remplace aucun éditeur.
SUITE_SIGNED_FROM = {
    "chroma": (0, 3, 21), "luma": (0, 5, 8), "aurora": (1, 0, 8),
    "sillage": (0, 4, 11), "dorion": (7, 1, 9), "rustmeeter": (0, 2, 22),
    "rustsynapse": (0, 10, 10), "rustify": (0, 19, 7),
    "rustrecord": (0, 0, 0),  # Aucune ancienne version de développement dispensée du contrôle.
}


@dataclass(frozen=True)
class OfficialInstaller:
    repo: str
    tag: str
    version: str
    asset: str
    size: int
    sha256: str

    def matches(self, plan, path):
        return (plan.get("native") is True and APPS[plan["app"]].repo == self.repo == plan.get("repo")
                and plan.get("tag") == self.tag and plan.get("commit") == self.tag.removeprefix("windows-")
                and plan.get("version") == self.version and plan.get("asset") == path.name == self.asset
                and plan.get("url") == f"https://github.com/devnsanchez/{self.repo}/releases/download/{self.tag}/{self.asset}"
                and type(plan.get("size")) is int and plan["size"] == self.size and plan.get("sha256") == self.sha256)


# Références historiques immuables. Seule une version strictement supérieure
# peut emprunter le nouveau canal de validation signé, à identité native égale.
OFFICIAL_INSTALLERS = {
    "rustrecord": OfficialInstaller(
        "RustRecord", "v0.3.0", "0.3.0",
        "RustRecord-0.3.0-x64.msi", 3162112,
        "863c4b900a1c912721c64990a758fa321d3e6dc7cf75cf5a0c46e641d19715a0"),
    "rustify": OfficialInstaller(
        "RustIfy", "v1.1.1", "1.1.1",
        "RustIfy-v1.1.1-x86_64-pc-windows-msvc.msi", 22483099,
        "cd64487a8727c93a41a4e3b418ba929fd28b22d140e7cdb3b17bd9c3488a553e"),
    "aurora": OfficialInstaller(
        "RustSteam", "windows-054a15e407840f7af3ef1d10ae6868ae105cdbaa", "1.0.11",
        "RustPilot-aurora-1.0.11-windows-x64.msi", 23871488,
        "6062b72886c0440073279457d376249c42254499f22710c3a2f65f1e1235b57e"),
    "dorion": OfficialInstaller(
        "RustCord", "windows-d77ac29d6a6b782458a90db649afe1b118cde0f8", "7.1.14",
        "RustPilot-dorion-7.1.14-windows-x64-setup.exe", 5258285,
        "aa86a461557cb37762d61c661f5a088a42373403811a608c3c7b075b0c19bd55"),
    "luma": OfficialInstaller(
        "RustFlix", "windows-6b3f34eae52b0cd6111e394cc3c584e0a924cb51", "1.7.0",
        "RustPilot-luma-1.7.0-windows-x64.msi", 50102272,
        "8db9ba8c0aa39c80246831d713b6e822431793135e9c137d04d1197ed19ad041"),
    "rustmeeter": OfficialInstaller(
        "RustMeeter", "v1.2.1", "1.2.1",
        "RustMeeter-1.2.1-windows-x64-setup.exe", 2805816,
        "683b5456ca7aa6eeb4a84c7afa7210bd4ccb46d2b60bcb6c44b7bf3e03be9428"),
    "chroma": OfficialInstaller(
        "RustCore-Chroma", "windows-3b91e319171230ee85fa0b86dab07e6c411822a3", "1.0.0",
        "RustPilot-chroma-1.0.0-windows-x64.msi", 2019328,
        "3a38451719788c7ce87eb6178f2ccb818c91144e6c46b5380b2f90a794995935"),
    "rustsynapse": OfficialInstaller(
        "RustSynapse", "windows-a515c768d0b427a8e0453151ea6beebb74c1f19f", "1.2.0",
        "RustPilot-rustsynapse-1.2.0-windows-x64.msi", 5242880,
        "1349c4e6bba10371145514d56887cdfab66fb7a4b523a3ccac29061f4fdbfb18"),
    "sillage": OfficialInstaller(
        "RustChrome", "windows-bee1e64559d5d85072648b4c9bcb1a9cd101275a", "1.0.6",
        "RustChrome-Setup-1.0.6-x64.exe", 458246717,
        "f6f17a61a6022cfefeef80a2e05ae2f93ac37245bceffc137f8144eac9ab1787"),
}


# Transition contrôlée pour ce bundle uniquement. Le MSI 1.0.0 reste
# épinglé séparément pour les installations historiques.
OFFICIAL_CHROMA_BUNDLE = OfficialInstaller(
    "RustCore-Chroma", "windows-0de9ba81929d92bee24c0de22830915ab78fc623", "1.1.1",
    "RustPilot-chroma-1.1.1-windows-x64-setup.exe", 3524046,
    "35330dc4d54be29bee0a60beb54cd83c18e7280af9d46143afbaeb871036ef15")


def system_powershell():
    import ctypes
    directory = ctypes.create_unicode_buffer(32768)
    length = ctypes.windll.kernel32.GetSystemDirectoryW(directory, len(directory))
    require(0 < length < len(directory), "Répertoire système Windows introuvable.")
    return Path(directory.value) / "WindowsPowerShell/v1.0/powershell.exe"


def installed_suite_worker():
    import ctypes
    directory = ctypes.create_unicode_buffer(260)
    # CSIDL_LOCAL_APPDATA du compte Windows, sans reprendre LOCALAPPDATA du processus.
    require(ctypes.windll.shell32.SHGetFolderPathW(None, 0x001C, None, 0, directory) == 0 and directory.value,
            "Dossier d’installation de RustApps introuvable.")
    return Path(directory.value) / "Programs/RustApps/RustPilot/RustApps-Update.exe"


def self_copy_matches(installed, worker):
    # RustPilot lance cette copie pour que Windows Installer puisse remplacer
    # le programme d'origine. Ne jamais admettre un autre emplacement ou
    # conserver les verrous des exécutables pendant la transaction MSI.
    if (worker.name != "RustApps-Update.exe" or not worker.is_absolute()
            or not re.fullmatch(r"RustApps-Update-[1-9][0-9]{0,9}-[1-9][0-9]{18}", worker.parent.name)):
        return False
    plain(worker)
    plain(installed)
    if not worker.parent.parent.samefile(Path(tempfile.gettempdir())) or worker.samefile(installed):
        return False
    expected = digest(installed)
    if not expected or not installed.stat().st_size:
        return False
    with locked_installer(installed, expected), locked_installer(worker, expected):
        return True


def trusted_self_worker(*, copy_only=False):
    if not FROZEN:
        return False
    try:
        worker = Path(sys.executable)
        installed = installed_suite_worker()
        if worker == installed:
            plain(worker)
            return not copy_only and worker.is_file()
        return self_copy_matches(installed, worker)
    except (OSError, RuntimeError):
        return False


def catalogue_identity(plan, path):
    """Reconstituer la ligne attendue depuis l'offre, jamais depuis le catalogue."""
    key = plan["app"]
    version, tag, sha = (plan.get(field) for field in ("version", "tag", "sha256"))
    size = plan.get("size")
    invalid = "Identité de publication incorrecte."
    require(key in APPS and not plan.get("source") and isinstance(version, str)
            and re.fullmatch(r"(?:0|[1-9][0-9]{0,4})(?:\.(?:0|[1-9][0-9]{0,4})){2}", version)
            and type(size) is int and 0 < size <= MAX_PACKAGE and isinstance(sha, str)
            and re.fullmatch(r"[a-f0-9]{64}", sha) and isinstance(tag, str), invalid)
    check_installer_release(key, version, sha)
    match = re.fullmatch(installer_pattern(key), path.name)
    require(match and match[1] == version and
            (tag == f"v{version}" if key in VERSION_TAGS else re.fullmatch(r"windows-[a-f0-9]{40}", tag)), invalid)
    candidate = OfficialInstaller(APPS[key].repo, tag, version, path.name, size, sha)
    require(candidate.matches(plan, path), invalid)
    return f"{key} {candidate.repo} {version} {tag} {path.name} {size} {sha}"


def verify_catalogue(plan, path, tools):
    identity = catalogue_identity(plan, path)
    script = tools / "Test-SuiteApproval.ps1"
    plain(script)
    require(script.is_file(), "Contrôleur du catalogue absent.")
    result = run(system_powershell(), "-NoProfile", "-NonInteractive", "-File", script,
                 "-Identity", identity, timeout=35)
    require(result == "OK", "Autorisation de publication non confirmée.")


def require_unsigned_offer(plan, path):
    """Vérifiable avec les seules métadonnées. Le fichier sera contrôlé à nouveau sous verrou."""
    key = plan["app"]
    package = OFFICIAL_CHROMA_BUNDLE if chroma_bundle(key, path.name) else OFFICIAL_INSTALLERS.get(key)
    require(FROZEN and package, "Paquet non signé hors de la liste des publications officielles autorisées.")
    check_installer_release(key, plan["version"], plan.get("sha256"))
    pinned = package.matches(plan, path)
    if not pinned and plan["version"] == package.version:
        raise RuntimeError("L’installateur non signé ne correspond pas au fichier officiel vérifié. "
                           "Installation suspendue.")
    if not pinned:
        version = plan["version"]
        floor = OFFICIAL_CHROMA_BUNDLE if key == "chroma" else package
        message = (f"Installateur non signé {version} refusé. RustApps exige une autorisation signée "
                   f"pour les versions après {floor.version}. Relancez la recherche plus tard.")
        require(isinstance(version, str) and re.fullmatch(r"[0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5}", version)
                and tuple(map(int, version.split("."))) > tuple(map(int, floor.version.split(".")))
                and (key != "chroma" or chroma_bundle(key, path.name)), message)
    worker = installed_suite_worker()
    plain(worker)
    require(Path(sys.executable) == worker and worker.is_file(), "Assistant RustApps installé requis.")
    if not pinned:
        try:
            verify_catalogue(plan, path, Path(sys._MEIPASS))
        except (AttributeError, OSError, RuntimeError, subprocess.SubprocessError):
            raise RuntimeError(message) from None
        package = OfficialInstaller(plan["repo"], plan["tag"], version, path.name, plan["size"], plan["sha256"])
    return package


def verify_official_installer(plan, path):
    package = require_unsigned_offer(plan, path)
    # native_update conserve son verrou de la validation jusqu'à la fin de
    # l’installation. Revérifier les octets épinglés à chaque tentative MSI.
    with locked_installer(path, package.sha256):
        require(path.stat().st_size == package.size, "Taille de l’installateur officiel incorrecte.")


PUBLISHER_CHECK = r"""
$ErrorActionPreference = 'Stop'
function Get-Publisher([string]$Path) {
    $s = Get-AuthenticodeSignature -LiteralPath $Path
    $c = $s.SignerCertificate
    if ($s.Status -eq 'NotSigned' -and !$c -and !$s.TimeStamperCertificate -and
        $s.SignatureType -eq 'None') { return 'NotSigned' }
    if ($s.Status -ne 'Valid' -or $s.SignatureType -ne 'Authenticode' -or
        !$s.TimeStamperCertificate -or !$c -or $c.Subject -eq $c.Issuer) { throw 'Signature' }
    $eku = $c.Extensions['2.5.29.37']
    if (!$eku -or '1.3.6.1.5.5.7.3.3' -notin $eku.EnhancedKeyUsages.Value) { throw 'Code signing' }
    $h = [Security.Cryptography.SHA256]::Create()
    try { return [BitConverter]::ToString($h.ComputeHash($c.RawData)).Replace('-', '').ToLowerInvariant() }
    finally { $h.Dispose() }
}
"""


def verify_suite_publisher(plan, path):
    key = plan["app"]
    if key == "rustapps":
        return  # scan_rustapps contrôle sa propre chaîne et ses fichiers extraits.
    version = plan["version"]
    require(key in SUITE_SIGNED_FROM and re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version),
            "Produit ou version inconnus.")
    check_installer_release(key, version, plan.get("sha256"))
    bundle = chroma_bundle(key, path.name)
    # Uniquement pour la maintenance des anciennes installations de développement.
    if (not bundle and not FROZEN and tuple(map(int, version.split("."))) < SUITE_SIGNED_FROM[key]
            and (key not in OFFICIAL_INSTALLERS or version != OFFICIAL_INSTALLERS[key].version)):
        return
    check = PUBLISHER_CHECK
    if FROZEN:
        check += "$pin = Get-Publisher $env:RP_WORKER\n"
        reference = {"RP_WORKER": sys.executable}
    else:
        pin = os.environ.get("RUSTSUITE_SIGNER_SHA256", "")
        require(re.fullmatch(r"[0-9a-fA-F]{64}", pin) and pin != "0" * 64,
                "Empreinte de référence absente. Utilisez l’assistant RustApps signé.")
        check += "$pin = $env:RP_EXPECTED\n"
        reference = {"RP_EXPECTED": pin.lower()}
    check += """
if ((Get-Publisher $env:RP_INSTALLER) -cne $pin) { throw 'Publisher' }
if ($pin -ceq 'NotSigned') { 'NotSigned' } else { 'OK' }
"""
    try:
        result = run(system_powershell(),
                     "-NoProfile", "-NonInteractive", "-Command", check,
                     env={"RP_INSTALLER": str(path), **reference})
    except (RuntimeError, OSError, subprocess.SubprocessError):
        result = ""
    if result == "NotSigned":
        verify_official_installer(plan, path)
        return "NotSigned"
    require(result == "OK", "Installation suspendue. Signature Authenticode, horodatage "
            "ou éditeur différent de celui de RustApps.")
    return "Valid"


def check_offer_permission(plan, path):
    """Un refus préalable évite le transfert. Il ne remplace jamais le contrôle des octets."""
    if not FROZEN:
        return
    key = plan["app"]
    check_installer_release(key, plan["version"], plan["sha256"])
    if key == "rustapps":
        require(trusted_self_worker(), "Copie de l’assistant RustApps non reconnue.")
    try:
        channel = run(system_powershell(), "-NoProfile", "-NonInteractive", "-Command",
                      PUBLISHER_CHECK + "Get-Publisher $env:RP_WORKER\n",
                      env={"RP_WORKER": sys.executable}, timeout=35)
    except (RuntimeError, OSError, subprocess.SubprocessError):
        channel = ""
    if re.fullmatch(r"[a-f0-9]{64}", channel):
        return  # Authenticode : le même éditeur devra signer le fichier téléchargé.
    require(channel == "NotSigned", "Signature Authenticode de l’assistant non confirmée.")
    if key != "rustapps":
        require_unsigned_offer(plan, path)
        return
    try:
        verify_catalogue(plan, path, Path(sys._MEIPASS))
        url = "https://raw.githubusercontent.com/devnsanchez/RustApps/main/docs/rustapps-msi-v1.txt"
        with request(url, accept="text/plain") as response:
            expected = " ".join(str(plan[k]) for k in ("version", "tag", "size", "sha256")).encode("ascii")
            require(response.status == 200 and response.geturl() == url and
                    response.read(257) in (expected, expected + b"\n", expected + b"\r\n"),
                    "Référence du MSI absente.")
    except (AttributeError, OSError, RuntimeError, http.client.HTTPException, subprocess.SubprocessError):
        raise RuntimeError("RustApps est publié. Autorisation signée ou registre MSI indisponible. "
                           "Vérifiez votre connexion puis réessayez plus tard.") from None


def check_space(key, folder, size, remaining=None):
    """Provision par volume : transfert restant, préparation et cible décompressée estimée."""
    needs = {}
    for location, count in ((folder, size if remaining is None else remaining),
                            (Path(tempfile.gettempdir()), size), (APPS[key].target, 2 * size)):
        base = next((p for p in (location, *location.parents) if p.is_dir()), None)
        require(base is not None, "Impossible de déterminer l’espace disponible.")
        volume = base.stat().st_dev
        needs[volume] = (base, count + needs.get(volume, (None, 0))[1])
    for base, needed in needs.values():
        free = shutil.disk_usage(base).free
        require(free >= needed, f"Espace insuffisant pour {APPS[key].title}. "
                f"Prévoyez {(needed + 1048575) // 1048576} Mo sur ce disque, {free // 1048576} Mo libres.")


def occupied(files):
    """Sonde Restart Manager sans aucune demande de fermeture, de redémarrage ou de focus."""
    import ctypes as c
    from ctypes import wintypes as w
    names = [str(file) for file in files if file.is_file()]
    if not names:
        return False
    try:
        rm = c.WinDLL("rstrtmgr.dll", winmode=0x800)  # LOAD_LIBRARY_SEARCH_SYSTEM32
        handle, session = w.DWORD(), c.create_unicode_buffer(33)
        if rm.RmStartSession(c.byref(handle), 0, session):
            return None
        try:
            resources = (w.LPCWSTR * len(names))(*names)
            if rm.RmRegisterResources(handle, len(names), resources, 0, None, 0, None):
                return None
            needed, count, reason = w.UINT(), w.UINT(), w.DWORD()
            status_code = rm.RmGetList(handle, c.byref(needed), c.byref(count), None, c.byref(reason))
            if status_code in (0, 234):  # ERROR_MORE_DATA indique des utilisateurs du fichier.
                return needed.value > 0
        finally:
            rm.RmEndSession(handle)
    except (AttributeError, OSError):
        pass
    return None


def validate_installer(plan, path):
    key = plan["app"]
    version = plan["version"]
    check_installer_release(key, version, plan.get("sha256"))
    match = re.fullmatch(installer_pattern(key), path.name)
    require(match and match[1] == version, "Nom de l’installateur incohérent.")
    publisher = verify_suite_publisher(plan, path)
    verify_native_identity(key, version, path)
    return publisher


def verify_native_identity(key, version, path):
    bundle = chroma_bundle(key, path.name)
    if bundle:
        command = r"""
$ErrorActionPreference = 'Stop'
$info = (Get-Item -LiteralPath $env:RP_INSTALLER).VersionInfo
$info.ProductName
$info.CompanyName
$info.ProductVersion
"""
        expected = [APPS[key].title, "RustCore", version]
    elif key in MSI:
        command = r"""
$ErrorActionPreference = 'Stop'
$installer = New-Object -ComObject WindowsInstaller.Installer
$db = $installer.OpenDatabase($env:RP_INSTALLER, 0)
foreach ($field in 'UpgradeCode', 'ProductVersion') {
    $query = $db.OpenView("SELECT Value FROM Property WHERE Property='$field'")
    $query.Execute()
    $query.Fetch().StringData(1)
    $query.Close()
}
"""
        expected = ["{" + MSI[key] + "}", version]
        if key == "rustrecord":
            command += r"""
foreach ($field in 'ProductName', 'Manufacturer', 'MSIRESTARTMANAGERCONTROL') {
    $query = $db.OpenView("SELECT Value FROM Property WHERE Property='$field'")
    $query.Execute()
    $query.Fetch().StringData(1)
    $query.Close()
}
if ($db.SummaryInformation(0).Property(7) -cnotmatch '^x64;') { throw 'Architecture' }
$scope = $db.OpenView("SELECT Value FROM Property WHERE Property='ALLUSERS'")
$scope.Execute()
if ($scope.Fetch()) { throw 'Scope' }
$scope.Close()
"""
            expected += ["RustRecord", "RustRecord", "Disable"]
    else:
        command = "(Get-Item -LiteralPath $env:RP_INSTALLER).VersionInfo.ProductVersion"
        expected = [version]
    values = run(system_powershell(),
                 "-NoProfile", "-NonInteractive", "-Command", command,
                 env={"RP_INSTALLER": str(path)}).splitlines()
    if bundle and values and values[-1] == version + ".0":
        values[-1] = version
    require(values == expected, "Produit ou version du programme d’installation incorrects.")


def check_rustify_sums(plan):
    manifest = plan["checksums"]
    with request(manifest["url"]) as response:
        data = response.read(manifest["size"] + 1)
    require(len(data) == manifest["size"] and hashlib.sha256(data).hexdigest() == manifest["sha256"],
            "Liste des empreintes RustIfy modifiée.")
    matches = [line for line in data.decode("ascii").splitlines() if line.endswith("  " + plan["asset"])]
    require(matches == [plan["sha256"] + "  " + plan["asset"]], "Empreinte MSI différente de checksums.txt.")


def update_local_rustify(plan, path, program):
    """Conserver l'intégration Windows historique sans exécuter le MSI ou son contenu."""
    import winreg
    files = rustify_msi().extract(path)
    require(rustify_version(path.parent / "payload" / program.name) in (plan["version"], plan["version"] + ".0"),
            "Version de RustIfy différente du MSI.")
    mapping = {program.parent / src.name: src for src in files}
    backup = CACHE / "rustify" / "backups" / uuid.uuid4().hex
    previous = registration("rustify")
    require(previous, "Inscription RustIfy introuvable.")
    changed = False

    def guard():
        require(program_path("rustify") == program and digest(program) == plan["before"]
                and registration("rustify") == previous and not status("rustify")["running"],
                "Session ouverte ou installation RustIfy modifiée.")
        require(all(digest(src) == expected for src, expected in files.items()),
                "Fichiers RustIfy modifiés pendant la préparation.")

    def verify():
        nonlocal changed
        require(all(digest(dest) == files[src] for dest, src in mapping.items()) and
                disk_version("rustify") in (plan["version"], plan["version"] + ".0"),
                "Fichiers installés différents du MSI RustIfy.")
        require(winreg.QueryValueEx(handle, "DisplayVersion")[0] == previous,
                "Version enregistrée de RustIfy modifiée.")
        winreg.SetValueEx(handle, "DisplayVersion", 0, winreg.REG_SZ, plan["version"])
        changed = True

    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUSTIFY_UNINSTALL, 0,
                        winreg.KEY_QUERY_VALUE | winreg.KEY_SET_VALUE) as handle:
        try:
            transaction(mapping, backup, guard, verify=verify)
        except Exception:
            if changed and winreg.QueryValueEx(handle, "DisplayVersion")[0] == plan["version"]:
                winreg.SetValueEx(handle, "DisplayVersion", 0, winreg.REG_SZ, previous)
            raise


def components(key, program, version):
    """Noms de composants fixés localement. Un reçu ne fournit jamais de chemin."""
    root = program.parent
    result = {"program": program}
    if key == "rustapps":
        for name in rustify_msi().rustapps_files(version).values():
            if name != APPS[key].exe:
                result[name] = rustapps_component(root, name)
    if key == "aurora":
        helper = ("ruststeam-html-helper.exe" if tuple(map(int, version.split("."))) >= (1, 0, 2)
                  else "aurora-html-helper.exe")
        result["helper"] = root / helper
    required = {
        "aurora": ("SDL3.dll", "steamclient.dll", "steamclient32.dll", "steamhost.exe"),
        "luma": ("moteur/libmpv-2.dll",),
        "rustrecord": ("Notices.txt", "README.md", "rustpilot.json"),
        "rustify": ("projectM-4.dll", "spotifast-installer.txt") if root == APPS[key].target else ("projectM-4.dll",),
        "sillage": ("extension/manifest.json", "engine/Chrome-bin/RustChrome.exe"),
        "chroma": ("chroma-cli.exe",),
        "dorion": ("Uninstall.exe",),
    }
    for name in required.get(key, ()):
        result[name] = root / name
    return result


def local_health(key, program, before, registered, disk, installed):
    valid = isinstance(registered, str) and re.fullmatch(r"[0-9]{1,5}\.[0-9]{1,5}\.[0-9]{1,5}", registered)
    files = components(key, program, registered) if valid else {"program": program}
    refs = {}
    if valid and installed.get("version") == registered:
        refs = {**installed.get("components", {}), "program": installed.get("sha256")}
    if key == "luma":
        refs["moteur/libmpv-2.dll"] = MPV_HASH
    hashes = {"program": before}
    missing, changed = [], []
    for name, file in files.items():
        if name != "program":
            hashes[name] = digest(file)
        if hashes[name] is None:
            missing.append(name)
        elif not file.stat().st_size or (refs.get(name) and hashes[name] != refs[name]):
            changed.append(name)
    if key == "sillage" and hashes.get("extension/manifest.json"):
        manifest = files["extension/manifest.json"]
        if manifest.stat().st_size > 1024 * 1024:
            changed.append("manifest")
        else:
            try:
                doc = json.loads(manifest.read_text("utf-8-sig"))
                if not isinstance(doc, dict) or doc.get("name") != APPS[key].title or doc.get("version_name") != registered:
                    changed.append("manifest")
            except ValueError:
                changed.append("manifest")
    invalid_version = not valid or (before is not None and disk not in (registered, registered + ".0"))
    snapshot = hashlib.sha256(json.dumps([key, registered, disk, hashes], sort_keys=True).encode()).hexdigest()
    return dict(missing=missing, changed=changed, invalid_version=invalid_version, snapshot=snapshot,
                files=list(files.values()), hashes=hashes, references=refs)


def repair_registration(key, program):
    if key == "rustify":
        return rustify_registration(program, inspect_missing=True)
    return registration(key)


def repair_guard(key, msi=None):
    """Suspendre toute réparation si la protection ou l'historique ne sont pas lisibles."""
    script = r"""
$ErrorActionPreference='Stop'
$ns = 'root/Microsoft/Windows/Defender'
$state = Get-CimInstance -Namespace $ns -ClassName MSFT_MpComputerStatus
if (!$state.AMServiceEnabled -or !$state.AntivirusEnabled -or !$state.RealTimeProtectionEnabled -or
    $state.AMRunningMode -ne 'Normal' -or $state.DefenderSignaturesOutOfDate -ne $false -or
    !$state.AntivirusSignatureVersion -or !$state.AMEngineVersion) { throw 'Protection' }
$prefs = Get-CimInstance -Namespace $ns -ClassName MSFT_MpPreference -Property ThreatIDDefaultAction_Actions
if (!$prefs) { throw 'Protection' }
foreach ($action in $prefs.ThreatIDDefaultAction_Actions) {
    if ($null -ne $action -and $action -notin 1,2,3,10) { throw 'Protection' }
}
$detections = Get-CimInstance -Namespace $ns -ClassName MSFT_MpThreatDetection -Property Resources
foreach ($d in $detections) {
    foreach ($r in $d.Resources) {
        foreach ($needle in @($env:RP_TARGET,$env:RP_CACHE,$env:RP_PACKAGE)) {
            if ($r -and $needle -and $r.IndexOf($needle,[StringComparison]::OrdinalIgnoreCase) -ge 0) { throw 'Alerte' }
        }
    }
}
'OK'
"""
    try:
        result = run(system_powershell(), "-NoProfile", "-NonInteractive", "-Command", script,
                     env={"RP_TARGET": str(APPS[key].target) + "\\", "RP_CACHE": str(CACHE / key) + "\\",
                          "RP_PACKAGE": msi.name if msi else ""}, timeout=35)
    except (OSError, RuntimeError, subprocess.SubprocessError):
        result = None
    require(result == "OK", "Réparation suspendue. Vérifiez la protection et l’historique de Microsoft Defender.")


def repair_local(key):
    require(FROZEN and key in REPAIR_MSI and Path(sys.executable) == installed_suite_worker(),
            "Réparation indisponible pour cette installation.")
    require(not pending_boot(read_receipt(key, "batch.json")), "Redémarrage de Windows requis avant la réparation.")
    program = program_path(key)
    require(program == APPS[key].target / APPS[key].exe, "Ancienne installation non prise en charge.")
    require(not status(key)["running"], "Quittez l’application avant de la réparer.")
    before = digest(program)
    disk = disk_version(key) if before else None
    version = repair_registration(key, program)
    installed = read_receipt(key, "installed.json")
    health = local_health(key, program, before, version, disk, installed)
    require(not health["invalid_version"] and version == rustify_msi().installed_version(MSI[key]),
            "Installation Windows non confirmée. Aucune réparation.")
    require(health["missing"] and not health["changed"], "Aucun fichier manquant réparable en toute sécurité.")
    require(occupied(health["files"]) is False, "Un fichier est occupé ou son état est inconnu.")
    require(all(not f.exists() or f.stat().st_nlink == 1 for f in health["files"]), "Lien de fichier refusé.")
    return dict(registered_version=version, before=before or "0" * 64, disk_version=disk,
                repair_snapshot=health["snapshot"])


def repair_plan(key, *, owns_install_lock=False):
    require(key in REPAIR_MSI and (owns_install_lock or not worker_running(key)), "Réparation indisponible.")
    state = repair_local(key)
    offer = release(key, latest(key, record_limit=False))
    require(offer and offer["native"] and offer["asset"].endswith(".msi")
            and offer["version"] == state["registered_version"],
            "Seul le MSI officiel de la version déjà enregistrée est admis pour la réparation.")
    plan = dict(app=key, repo=APPS[key].repo, pending=False, running=False, close_pid=0, batch_protocol=1,
                repair=True, install=False, migration=False, current=False, **state, **offer)
    path = Path(offer["asset"])
    check_offer_permission(plan, path)
    repair_guard(key, path)
    return plan


def same_msi_product(key, path):
    """Même version et même UpgradeCode ne suffisent pas à identifier le produit installé."""
    script = r"""
$ErrorActionPreference='Stop'
$wi = New-Object -ComObject WindowsInstaller.Installer
$db = $wi.OpenDatabase($env:RP_INSTALLER, 0)
$q = $db.OpenView("SELECT Value FROM Property WHERE Property='ProductCode'")
$q.Execute()
$product = $q.Fetch().StringData(1)
$q.Close()
$package = $db.SummaryInformation(0).Property(9)
$guid = '^\{[a-fA-F0-9]{8}(?:-[a-fA-F0-9]{4}){3}-[a-fA-F0-9]{12}\}$'
if ($product -notmatch $guid -or $package -notmatch $guid -or
    $wi.ProductState($product) -ne 5 -or $wi.ProductInfo($product, 'PackageCode') -ne $package -or
    $wi.ProductInfo($product, 'AssignmentType') -ne '0') { throw 'Produit' }
'OK'
"""
    try:
        result = run(system_powershell(), "-NoProfile", "-NonInteractive", "-Command", script,
                     env={"RP_INSTALLER": str(path)}, timeout=30)
    except (OSError, RuntimeError, subprocess.SubprocessError):
        result = None
    require(key in REPAIR_MSI and result == "OK", "Le MSI ne correspond pas au produit Windows installé.")


def launch_repair(plan, path, registered):
    key = plan["app"]
    require(key in REPAIR_MSI and plan.get("job") and not plan.get("close_pid") and not plan.get("running")
            and registered == plan["registered_version"] == plan["version"] and path.suffix == ".msi",
            "Réparation non autorisée.")
    check_installer_release(key, plan["version"], plan["sha256"])
    verify_native_identity(key, plan["version"], path)
    same_msi_product(key, path)
    repair_guard(key, path)
    local = repair_local(key)
    require(local["repair_snapshot"] == plan["repair_snapshot"] and local["registered_version"] == registered
            and local["before"] == (plan["before"] or "0" * 64) and not status(key)["running"],
            "Le diagnostic a changé. Réparation annulée.")
    # /f ignorerait les propriétés de protection de la session. /i avec REINSTALL
    # réutilise le MSI contrôlé (v) pour les seuls fichiers manquants (p).
    run(system_powershell().parents[2] / "msiexec.exe", "/i", path, "/qn", "/norestart",
        "REINSTALL=ALL", "REINSTALLMODE=vp", "REBOOT=ReallySuppress", "MSIRESTARTMANAGERCONTROL=Disable",
        timeout=900, installer=key)


def launch_installer(plan, path, registered, *, reviewed_msi=None):
    key = plan["app"]
    app = APPS[key]
    program = program_path(key)
    plain(program)
    require(not status(key)["running"], "L’application a été rouverte. Installation suspendue.")
    require(digest(program) == plan["before"], "L’installation a changé pendant le téléchargement.")
    if FROZEN and plan["before"]:
        require(occupied([program]) is not True,
                "Un processus utilise encore le programme. Attendez sa fermeture puis réessayez.")
    if plan.get("repair"):
        launch_repair(plan, path, registered)
        return program
    if "repair_version" in plan:
        # Revérifier sous verrou après le téléchargement, avant de confier le MSI à Windows.
        require(os.environ.get("RUSTPILOT_CLOSED_ONLY") == "1"
                and rustapps_repair_version(plan) == plan["repair_version"],
                "L’installation de RustApps a changé pendant le téléchargement.")
    if plan["before"]:
        require(disk_version(key) == plan["disk_version"], "La version installée a changé.")
    if key == "rustify":
        require(bool(registered) == bool(plan["before"]), "Installation RustIfy modifiée.")
    if key == "rustrecord":
        check_record_registration(registered, plan["disk_version"])
        require(registration(key) == registered and not status(key)["running"],
                "RustRecord a été rouvert ou modifié. Installation suspendue.")
    if key == "rustify" and program.parent != app.target:
        update_local_rustify(plan, path, program)
    elif key == "rustapps" and reviewed_msi is not None:
        # Les scripts des anciennes versions ne connaissent pas ce format de
        # preuve. Seul le MSI validé par le contrôle complet sous verrou est admis.
        require(registered == plan.get("disk_version") and registered and plan["before"]
                and reviewed_msi.get("Defender") == "OK" and reviewed_msi.get("Version") == plan["version"]
                and reviewed_msi.get("SHA256") == plan["sha256"] == digest(path)
                and approved_unsigned_update(plan, path, reviewed_msi, None),
                "MSI RustApps différent du contrôle.")
        run(system_powershell().parents[2] / "msiexec.exe", "/i", path, "/qn", "/norestart",
            "REBOOT=ReallySuppress", "MSIRESTARTMANAGERCONTROL=Disable", timeout=900, installer=key)
    elif key == "rustapps" and plan["before"] and registered:
        rustapps_msi(path, apply=True)
    elif chroma_bundle(key, path.name):
        run(path, "/quiet", "/norestart", cwd=path.parent, timeout=900, installer=key)
    elif key in MSI:
        run(Path(os.environ["SystemRoot"]) / "System32/msiexec.exe", "/i", path, "/qn",
            "/norestart", "REBOOT=ReallySuppress", "MSIRESTARTMANAGERCONTROL=Disable", timeout=900,
            installer=key)
    elif key == "rustmeeter" and plan["before"]:
        install_meter(plan, path.parent, lambda: require(not status(key)["running"], "Mixeur ouvert."))
    else:
        run(path, "/S", cwd=path.parent, timeout=900, installer=key)
    return program


INSTALL_QUEUE = "En attente de l’autre installation"


@contextlib.contextmanager
def installation_slot(cancel, report, *, timeout=1800, self_update=False):
    """Un seul installateur de la suite par compte Windows, même entre assistants."""
    deadline = time.monotonic() + timeout
    heartbeat = None
    with contextlib.ExitStack() as stack:
        while True:
            require(not cancel.is_set(), "Mise à jour annulée.")
            now = time.monotonic()
            if self_update and client_updates_pending():
                # La fermeture manuelle d'un client ou une pause n'est pas un conflit MSI.
                if isinstance(cancel, BatchControl):
                    cancel.waiting_clients = True
                if report and (heartbeat is None or now >= heartbeat):
                    report(INSTALL_QUEUE, "RustApps attend les autres applications. Les pauses restent respectées.")
                    heartbeat = now + 20
                cancel.wait(0.5)
                deadline += time.monotonic() - now
                continue
            if isinstance(cancel, BatchControl):
                cancel.waiting_clients = False
            require(now < deadline, "Une autre installation prend trop de temps. Réessayez après sa fin.")
            try:
                stack.enter_context(locked("suite", "install.lock"))
                break
            except Busy:
                if report and (heartbeat is None or now >= heartbeat):
                    report(INSTALL_QUEUE, "Une autre installation est en cours. Reprise automatique dès sa fin.")
                    heartbeat = now + 20
                cancel.wait(min(0.5, deadline - now))
        require(not cancel.is_set(), "Mise à jour annulée.")
        yield


def client_updates_pending():
    return any(key != "rustapps" and (CACHE / key / "after-exit.lock").is_file() and waiting(key)
               for key in APPS)


def install_native(plan, path, *, cancel=None, report=None, proof=None):
    # Le téléchargement et l’attente de fermeture ne réservent jamais le créneau.
    # Refaire les contrôles sous verrou, y compris après une longue attente.
    if cancel is None:
        cancel = threading.Event()
    with installation_slot(cancel, report, self_update=plan["app"] == "rustapps"):
        if report:
            note = ("Dernier contrôle Microsoft Defender avant installation…" if plan["app"] == "rustapps"
                    else "Dernier contrôle du paquet avant installation…")
            report("Vérification", note)
        return _install_native(plan, path, cancel, report, proof)


def previous_confirmed(plan, registered):
    """Constat après échec MSI, sans tentative de réinstallation ou de rétrogradation."""
    key = plan["app"]
    if not FROZEN or key not in REPAIR_MSI or plan.get("repair") or not registered or not plan.get("before"):
        return False
    try:
        program = program_path(key)
        if not (registered == registration(key) == rustify_msi().installed_version(MSI[key])
                and registered != plan["version"] and digest(program) == plan["before"]
                and disk_version(key) == plan["disk_version"]):
            return False
        health = local_health(key, program, plan["before"], registered, plan["disk_version"],
                              read_receipt(key, "installed.json"))
        return not (health["missing"] or health["changed"] or health["invalid_version"])
    except (RuntimeError, ValueError, OSError, TypeError, KeyError, subprocess.SubprocessError):
        return False


def _install_native(plan, path, cancel, report, proof):
    key = plan["app"]
    app = APPS[key]
    reboot = False
    def registered_now():
        if plan.get("repair"):
            return repair_registration(key, program_path(key))
        return registration(key) if key in MSI else None
    registered = registered_now()
    # Seul MSI 1618 garantit que la transaction n'a pas démarré. L'appelant
    # garde le verrou du paquet. Chaque tentative revérifie l'état local.
    for delay in (2, 5, 10, None):
        try:
            if key == "rustapps":
                # L'attente de fermeture peut durer plusieurs heures. Refaire le contrôle
                # sous verrou et à chaque reprise MSI, même pour une réparation locale.
                proof = scan_rustapps(plan, path, proof)
            else:
                if verify_suite_publisher(plan, path) == "NotSigned":
                    verify_native_identity(key, plan["version"], path)
            if report:
                report("Installation", "Installation Windows et contrôle de la version…")
            require(not cancel.is_set(), "Mise à jour annulée.")
            if key == "rustapps" and proof and proof.get("Authenticode") == "NotSigned":
                program = launch_installer(plan, path, registered, reviewed_msi=proof)
            else:
                program = launch_installer(plan, path, registered)
            break
        except InstallerError as error:
            if (error.msi or error.bundle) and error.code == 3010:
                reboot = True
                if report:
                    report("Redémarrage requis", "Windows demande un redémarrage. Vérification des fichiers…")
                program = program_path(key)
                break
            if not (error.msi and error.code == 1618 and delay):
                if error.msi and error.code != 1618 and previous_confirmed(plan, registered):
                    raise RuntimeError(f"MSI (code {error.code}). Échec de la mise à jour. "
                                       f"La version précédente {registered} reste installée et contrôlée.") from None
                raise
            time.sleep(delay)
            require(digest(path) == plan["sha256"], "Installateur modifié. Installation annulée.")
            require(registered_now() == registered, "L’inscription Windows a changé. Relancez la recherche.")
    if key in ("aurora", "luma", "dorion"):
        program = installer_target(key, plan["version"])
        plain(program)
        require(program_path(key) == program, f"Emplacement de {app.title} non confirmé.")
    if key == "rustmeeter":
        program = program_path(key)
    if key == "sillage":
        program = program.parent / app.exe
        require(program_path(key) == program, "Emplacement de RustChrome non confirmé.")
    require(digest(program) and registration(key) == plan["version"],
            "Windows ne confirme pas l’installation de la version demandée.")
    version = disk_version(key)
    require(version in (plan["version"], plan["version"] + ".0"), "Version installée incohérente.")
    if plan.get("repair"):
        repair_guard(key, path)
        health = local_health(key, program, digest(program), registration(key), version, read_receipt(key, "installed.json"))
        require(not health["missing"] and not health["changed"] and not health["invalid_version"]
                and rustify_msi().installed_version(MSI[key]) == plan["version"],
                "La réparation de cette installation n’a pas pu être confirmée.")
    if key == "rustrecord":
        check_record_registration(plan["version"], version)
        require(all(digest(program.parent / name) for name in ("Notices.txt", "README.md", "rustpilot.json")),
                "Installation RustRecord incomplète.")
    if key == "dorion":
        require((app.target / "Uninstall.exe").is_file(), "Installation RustCord incomplète.")
    if key == "rustify":
        require(program == program_path(key) and digest(program.parent / "projectM-4.dll"),
                "Installation RustIfy incomplète.")
    if key == "luma":
        require(digest(program.parent / "moteur/libmpv-2.dll") == MPV_HASH, "Moteur RustFlix incorrect.")
    if key == "sillage":
        manifest = json.loads((program.parent / "extension/manifest.json").read_text("utf-8-sig"))
        require(manifest.get("name") == app.title and manifest["version_name"] == plan["version"] and
                (program.parent / "engine/Chrome-bin" / app.exe).is_file(), "Extension ou moteur RustChrome incorrect.")
    if key == "aurora":
        helper = ("ruststeam-html-helper.exe" if tuple(map(int, plan["version"].split("."))) >= (1, 0, 2)
                  else "aurora-html-helper.exe")
        require(all((program.parent / name).is_file() for name in (
            helper, "SDL3.dll", "steamclient.dll", "steamclient32.dll", "steamhost.exe")),
            "Composants RustSteam incomplets.")
    if key in ("chroma", "rustapps"):
        require((app.target / ("chroma-cli.exe" if key == "chroma" else "rustapps-cli.exe")).is_file(),
                "Composant de pilotage absent.")
    if key == "rustapps":
        if report:
            report("Installation", "Microsoft Defender vérifie les sept fichiers installés de RustApps…")
        verify_installed_rustapps(plan, path, proof)
        remember(plan, expected=proof["Hashes"]["RustApps.exe"])
    else:
        remember(plan)
    return reboot


def reopen(plan):
    key = plan["app"]
    if not status(key)["running"]:
        run(PILOT, "list", key, "state")
        run(PILOT, "start", key)
    for _ in range(20):
        info = status(key)
        if info["running"] and (info.get("online") or (key == "rustify" and info.get("main_running"))):
            version = info.get("instance", {}).get("version")
            require(not version or version in (plan["version"], plan["version"] + ".0"), "Une autre version est encore ouverte.")
            return
        time.sleep(0.5)
    raise RuntimeError("Version installée. La réouverture n’a pas pu être confirmée.")


ORIGINALS = {
    "dorion": ("Discord", "Discord.Discord", "Discord"),
    "aurora": ("Steam", "Valve.Steam", "steam,steamwebhelper"),
    "rustify": ("Spotify", "Spotify.Spotify", "Spotify"),
}


def original_busy(names):
    shell = Path(os.environ["SystemRoot"]) / "System32/WindowsPowerShell/v1.0/powershell.exe"
    return run(shell, "-NoProfile", "-NonInteractive", "-Command",
               "if (Get-Process -Name ($env:RP_NAMES -split ',') -ErrorAction SilentlyContinue) { 'busy' } else { 'idle' }",
               env={"RP_NAMES": names}, timeout=15) != "idle"


def original_command(verb, package, *flags):
    # No shell, no source changes, no force, no package installation or reboot.
    winget = LOCAL / "Microsoft/WindowsApps/winget.exe"
    args = [winget, verb, "--id", package, "--exact", "--source", "winget",
            "--disable-interactivity", *flags]
    proc = subprocess.run(args, stdin=subprocess.DEVNULL, capture_output=True,
                          creationflags=subprocess.CREATE_NO_WINDOW,
                          timeout=600 if verb == "upgrade" else 60)
    if proc.returncode & 0xffffffff == 0x8A150014:
        return False
    if proc.returncode:
        raise RuntimeError("WinGet indisponible.")
    if verb == "list":
        return any(package.encode() in line.split() for line in proc.stdout.splitlines())
    return True


def update_original(key):
    title, package, names = ORIGINALS[key]
    def outcome(state, note):
        return dict(app=key, state=state, message=f"{title} · {note}")
    try:
        with locked(key, "original.lock"):
            if not original_command("list", package):
                return outcome("missing", "aucune installation reconnue par WinGet.")
            if not original_command("list", package, "--upgrade-available"):
                return outcome("current", "aucune mise à jour proposée par WinGet.")
            if original_busy(names):
                return outcome("busy", "quittez le logiciel puis réessayez.")
            if (not original_command("upgrade", package, "--silent") or
                    not original_command("list", package) or
                    original_command("list", package, "--upgrade-available")):
                return outcome("error", "mise à jour non confirmée.")
            return outcome("done", "mise à jour vérifiée par WinGet.")
    except (OSError, RuntimeError, subprocess.SubprocessError):
        return outcome("error", "vérification impossible. Vérifiez WinGet et les autorisations.")


def native_update(plan, folder, report, cancel, batch):
    key = plan["app"]
    path = folder / plan["asset"]
    report("Vérification", "Contrôle de l’autorisation et de l’espace disponible…")
    check_offer_permission(plan, path)
    need = plan["size"]
    if isinstance(cancel, BatchControl):
        need += plan["size"] - cached_size(plan)
    check_space(key, folder, plan["size"], need)
    if cancel.is_set():
        return
    report("Téléchargement", "Préparation du transfert…")
    download(plan, path, cancel, report)
    if cancel.is_set():
        return
    report("Vérification", "Contrôle du produit, de la version et de l’empreinte SHA-256…")
    with locked_installer(path, plan["sha256"]):
        validate_installer(plan, path)
        if key == "rustify":
            check_rustify_sums(plan)
        proof = None
        if key == "rustapps" and plan["running"]:
            report("Vérification", "Microsoft Defender analyse le MSI et les sept fichiers de RustApps…")
            proof = scan_rustapps(plan, path)
            # Laisser le suivi du lot accessible tant qu'un client se met à jour.
            if client_updates_pending() and not cancel.is_set():
                with installation_slot(cancel, report, self_update=True):
                    pass
        if cancel.is_set():
            return
        if isinstance(cancel, BatchControl):
            cancel.checkpoint(force=True)
        if plan.get("repair"):
            require(not status(key)["running"], "Session ouverte depuis le diagnostic. Réparation annulée.")
            restart = False
        else:
            restart = wait_for_exit(plan, report, cancel, batch)
        if cancel.is_set():
            return
        reboot = install_native(plan, path, cancel=cancel, report=report, proof=proof)
    result = f"{APPS[key].title} {plan['version']} est installé."
    if plan.get("repair"):
        result = f"Réparation de {APPS[key].title} {plan['version']} vérifiée."
    if reboot:
        report("Mise à jour installée", result + " · Redémarrez Windows pour terminer l’installation.", True)
        return True
    # Les logiciels d'origine ont leur propre commande --original. L'installation
    # d'un client Rust ne délègue jamais à WinGet une modification indépendante.
    if restart:
        report("Réouverture", "Vérification de la nouvelle session…")
        try:
            reopen(plan)
            result += " L’application a redémarré."
        except (RuntimeError, ValueError, OSError, subprocess.SubprocessError):
            result += " Réouverture non confirmée. Vérifiez la session avant de relancer."
    report("Mise à jour installée", result, True)


def apply(plan, report, cancel, *, batch=False):
    key = plan["app"]
    if not batch:
        require(not plan["current"] and not plan["pending"], "Aucune mise à jour à installer.")
    # Une simple offre ouverte n'est pas une installation. On laisse finir
    # un contrôle manuel en cours, sans attendre une autre installation.
    with (locked(key, "after-exit.lock"), locked(key, timeout=30 if batch else 0),
          tempfile.TemporaryDirectory(prefix="release-", dir=CACHE / key) as folder):
        if batch:
            plan = confirmed_batch(plan)
        else:
            remote = release(key, latest(key))
            require(remote and all(plan[k] == v for k, v in remote.items()),
                    "La publication a changé. Relancez la recherche.")
        require(digest(program_path(key)) == plan["before"],
                "L’installation a changé. Relancez la recherche.")
        require(plan.get("native"), "Seuls les installateurs Windows sont pris en charge.")
        try:
            result = native_update(plan, Path(folder), report, cancel, batch)
        except TransferInterrupted:
            raise  # Reprise possible uniquement avec le même SHA-256 et une nouvelle offre contrôlée.
        except Exception:
            if isinstance(cancel, BatchControl) and cancel.transfer_started:
                discard_transfer(plan)
            raise
        if isinstance(cancel, BatchControl):
            discard_transfer(plan)
        return result


def discard_transfer(plan):
    with contextlib.suppress(RuntimeError, OSError):
        path = transfer_path(plan)
        plain(path)
        path.unlink(missing_ok=True)


class Cancelled(RuntimeError):
    pass


JOB_KEYS = ("app", "job", "commit", "sha256")


def matches_job(data, identity):
    return all(data.get(field) == identity[field] for field in JOB_KEYS)


def submit_control(key, raw):
    """Seule l'identité du travail actif est acceptée. Aucun chemin ou argument d'exécution."""
    def fields(pairs):
        require(len(dict(pairs)) == len(pairs), "Champ de contrôle dupliqué.")
        return dict(pairs)

    require(key in APPS and len(raw) <= 1024, "Commande de transfert invalide.")
    command = json.loads(raw, object_pairs_hook=fields)
    invalid = "Commande de transfert invalide."
    require(isinstance(command, dict) and set(command) - {"limit_kib"} == {*JOB_KEYS, "action"}
            and all(type(command[k]) is str for k in JOB_KEYS)
            and command["app"] == key and re.fullmatch(r"[a-f0-9]{32}", command["job"])
            and re.fullmatch(r"[a-f0-9]{64}", command["sha256"])
            and re.fullmatch(r"v\d{1,5}\.\d{1,5}\.\d{1,5}" if key in VERSION_TAGS else r"[a-f0-9]{40}",
                             command["commit"]), invalid)
    action = command["action"]
    require(action in ("pause", "resume", "cancel", "limit"), invalid)
    if "limit_kib" in command or action == "limit":
        require(type(command.get("limit_kib")) is int and 0 <= command["limit_kib"] <= 1048576, invalid)
    with locked(key, "control.lock", timeout=2):
        receipt = read_receipt(key, "batch.json")
        allowed = ("downloading", "paused")
        if action == "cancel" and receipt.get("cancellable") is True:
            allowed += ("waiting",)
        require(matches_job(receipt, command) and receipt.get("state") in allowed and worker_running(key),
                "Cette opération n’accepte plus de commande.")
        current = read_receipt(key, "control.json")
        if not matches_job(current, command):
            current = {k: command[k] for k in JOB_KEYS}
        require(current.get("action") != "cancel", "Annulation déjà demandée.")
        if action != "limit":
            current["action"] = action
        if "limit_kib" in command:
            current["limit_kib"] = command["limit_kib"]
        save(CACHE / key / "control.json", current)
    return command


class BatchControl:
    """Interruption coopérative avant l’installation, sans toucher à une transaction lancée."""
    def __init__(self, intent, record):
        self.identity = {k: intent[k] for k in JOB_KEYS}
        self.record = record
        self.transferring = self.committed = self.natural_wait = False
        self.transfer_started = self.waiting_clients = False
        self.limit = int(intent.get("limit_kib", 0))
        self.next_check = 0
        self.reset_meter()

    def reset_meter(self):
        self.started = self.deadline = time.monotonic()
        self.received = 0
        self.metrics = {}

    def chunk_size(self):
        return min(256 * 1024, self.limit * 256) if self.limit else 256 * 1024

    def account(self, received, remaining):
        if self.limit:
            self.deadline += received / (self.limit * 1024)
            self.wait(max(0, self.deadline - time.monotonic()))
        self.received += received
        elapsed = time.monotonic() - self.started
        if elapsed >= 0.25:
            speed = max(1, int(self.received / elapsed))
            self.metrics = dict(speed_bps=speed, eta_seconds=(remaining + speed - 1) // speed)

    def checkpoint(self, *, force=False):
        if self.committed or (not force and time.monotonic() < self.next_check):
            return
        paused, heartbeat = False, 0
        pause_deadline = time.monotonic() + TRANSFER_TTL
        while True:
            state = read_receipt(self.identity["app"], "control.json")
            self.next_check = time.monotonic() + 0.25
            if not matches_job(state, self.identity):
                return
            limit = state.get("limit_kib", self.limit)
            if type(limit) is int and 0 <= limit <= 1048576 and limit != self.limit:
                self.limit = limit
                self.reset_meter()
            if state.get("action") == "cancel":
                raise Cancelled("Opération annulée avant l’installation.")
            if not self.transferring or state.get("action") != "pause":
                if paused:
                    self.reset_meter()
                    self.record("downloading", "Reprise du téléchargement…")
                return
            if time.monotonic() >= pause_deadline:
                raise Cancelled("Pause expirée après 48 heures. Vérifiez la publication avant de reprendre.")
            if time.monotonic() >= heartbeat:
                self.record("paused", "Téléchargement en pause.")
                heartbeat = time.monotonic() + 10
            paused = True
            time.sleep(0.25)

    def is_set(self):
        self.checkpoint()
        return False

    def wait(self, delay):
        deadline = time.monotonic() + delay
        while (remaining := deadline - time.monotonic()) > 0:
            self.checkpoint()
            time.sleep(min(0.25, remaining))
        return False


def batch_update(key, raw):
    intent = batch_request(key, raw)
    path = CACHE / key / "batch.json"
    identity = {field: intent[field] for field in JOB_KEYS}
    progress = {"next": 0.0, "bytes": {}, "result": "", "reboot": False}

    def record(state, message, **extra):
        if state == "downloading":
            extra.update(control.metrics)
        save(path, dict(**identity, **progress["bytes"], **extra, state=state, message=message,
                        limit_kib=control.limit, reboot_required=progress["reboot"], updated=int(time.time())))

    def report(step, message, done=False, downloaded=None, total=None):
        if downloaded is not None:
            progress["bytes"] = dict(downloaded=downloaded, total=total)
        if done:
            progress["result"] = message
            return  # L'état final vient après la fermeture des verrous et du dossier temporaire.
        if step == "Vérification":
            progress["bytes"] = {}
            record("checking", message)
        elif step == "Installation à la fermeture":
            record("waiting", message, cancellable=control.natural_wait)
        elif step == INSTALL_QUEUE:
            record("waiting", message, queued=True, cancellable=control.waiting_clients)
        elif step == "Redémarrage requis":
            progress["reboot"] = True
            record("installing", message)
        elif step in ("Installation", "Réouverture"):
            if not control.committed:
                with locked(key, "control.lock", timeout=2):
                    control.checkpoint(force=True)
                    control.committed = True
                    record("installing", message)
                return
            record("installing", message)
        elif step != "Téléchargement" or downloaded == total or time.monotonic() >= progress["next"]:
            record("downloading", message)
            progress["next"] = time.monotonic() + 0.5

    # Un autre lot actif reste propriétaire de son suivi, y compris pendant
    # la vérification initiale et la libération des verrous d'installation.
    with locked(key, "batch.lock"):
        if intent.get("repair") == "1":
            require(not pending_boot(read_receipt(key, "batch.json")), "Redémarrage de Windows requis avant la réparation.")
        control = BatchControl(intent, record)
        record("checking", "Vérification de la publication et de l’installation…")
        try:
            reboot = apply(intent, report, control, batch=True)
        except Cancelled as error:
            record("cancelled", str(error))
            return
        except Exception as error:
            # Ne jamais envoyer de chemin privé ni de sortie d'un installateur à la bibliothèque.
            message = str(error) if isinstance(error, RuntimeError) else ""
            if not message or len(message) > 240 or re.search(r"[/\\\r\n]|\.exe \(", message):
                message = "Mise à jour interrompue. Vérifiez l’installation et relancez la recherche."
            if progress["reboot"]:
                message = "Redémarrage requis. Installation non confirmée. " + message[:180]
                record("reboot", message, verified=False)
            elif isinstance(error, InstallationUncertain):
                record("unknown", message)
            else:
                record("error", message, retryable=isinstance(error, TransferInterrupted) and not control.committed)
            return
        progress["reboot"] |= reboot is True
        record("reboot" if progress["reboot"] else "done", progress["result"] or "Installation vérifiée.", verified=True)


def recently_notified(path, version, now):
    """Only throttle automatic reminders. Never reuse an installation plan."""
    try:
        plain(path)
        with path.open("rb") as file:
            data = json.loads(file.read(256))
        return (isinstance(data, dict) and data.get("version") == version
                and type(data.get("time")) is int and 0 <= now - data["time"] < 86400)
    except (OSError, ValueError, RuntimeError):
        return False


def startup(key):
    # Une recherche silencieuse ne doit pas bloquer le bouton manuel.
    if waiting(key):
        return
    for attempt in range(2):
        try:
            plan = fetch(key)
            if plan["current"] or plan["pending"]:
                return
            info = status(key)
            if not info["running"] or (key == "rustify" and info.get("main_running") is False):
                return
            if (plan.get("install") or plan.get("migration")) and plan.get("disk_version") and not newer(
                    key, plan, plan["disk_version"], {}, plan.get("before")):
                return
        except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError):
            if attempt == 0:
                time.sleep(25)
            continue
        with locked(key, "offer.lock"):
            marker = CACHE / key / "notification.json"
            version = plan.get("version")
            if version and recently_notified(marker, version, int(time.time())):
                return
            window(key, plan)
            if version:
                with contextlib.suppress(OSError, RuntimeError):
                    save(marker, {"version": version, "time": int(time.time())})
        return


def window(key, initial=None):
    def check():
        with locked(key):
            return fetch(key)

    icon = suite_icon(key)
    name = APPS[key].title
    local_tool("update_window").show(name, icon, check, apply, initial)


def suite_icon(key):
    """Les identifiants de protocole et les images de présentation sont indépendants."""
    assets = Path(sys._MEIPASS) / "icons" if FROZEN else ROOT.parent / "RustApps" / "assets/suite"
    title = {"aurora": "ruststeam", "sillage": "rustchrome", "luma": "rustflix",
             "dorion": "rustcord", "chroma": "rustcorechroma"}.get(key, key)
    preferred = assets / f"{title}.png"
    previous = assets / f"{key}.png"
    if not preferred.is_file() and key != "dorion" and previous.is_file():
        return previous
    return preferred


def verify_official_only(key):
    """Contrôler le fichier qu'utiliserait le parcours normal, sans installer ni fermer."""
    require(key in OFFICIAL_INSTALLERS and BATCH_ENV not in os.environ
            and not os.environ.get("RUSTPILOT_UPDATE_STARTUP"), "Demande non compatible.")
    with tempfile.TemporaryDirectory(prefix="RustApps-Verify-") as temp:
        # latest() ne doit pas mémoriser le quota GitHub dans le profil pendant ce test.
        offer = release(key, latest(key, record_limit=False))
        require(offer and offer.get("native") is True, "Aucune publication native.")
        plan = dict(app=key, repo=APPS[key].repo, **offer)
        path = Path(temp) / plan["asset"]
        download(plan, path, threading.Event(), lambda *args: None)
        with locked_installer(path, plan["sha256"]):
            status = validate_installer(plan, path)
            require(status in ("Valid", "NotSigned"), "Éditeur non confirmé.")
            if key == "rustify":
                check_rustify_sums(plan)
            checksum, size = digest(path), path.stat().st_size
            require(checksum == plan["sha256"] and size == plan["size"], "Fichier modifié.")
            return dict(app=key, repo=plan["repo"], version=plan["version"], commit=plan["commit"],
                        asset=path.name, url=plan["url"], sha256=checksum, size=size,
                        verified=True, signed=status == "Valid", installed=False)


def read_receipt(key, name):
    path = CACHE / key / name
    plain(path)
    if not path.is_file():
        return {}
    with path.open("rb") as stream:
        raw = stream.read(16385)
    require(len(raw) <= 16384, "Reçu trop long.")
    data = json.loads(raw)
    require(isinstance(data, dict), "Reçu invalide.")
    return data


def worker_running(key):
    # Vérifier le verrou existant, sans créer de fichier ni attendre le travailleur.
    for name in ("batch.lock", "after-exit.lock"):
        path = CACHE / key / name
        plain(path)
        try:
            with path.open("rb", buffering=0) as stream:
                # Une lecture en fin de fichier ne détecte pas un verrou sur un fichier vide.
                import msvcrt
                msvcrt.locking(stream.fileno(), msvcrt.LK_NBRLCK, 1)
                msvcrt.locking(stream.fileno(), msvcrt.LK_UNLCK, 1)
        except FileNotFoundError:
            continue
        except OSError:
            return True
    return False


def pending_boot(receipt):
    import ctypes
    ticks = ctypes.windll.kernel32.GetTickCount64
    ticks.restype = ctypes.c_ulonglong
    return bool(receipt.get("reboot_required") and time.time() - ticks() / 1000 <= receipt.get("updated", 0) + 2)


def diagnose(key, raw):
    """Relecture locale exclusivement. Un reçu perdu n'autorise jamais à rejouer le MSI."""
    def fields(pairs):
        require(len(dict(pairs)) == len(pairs), "Champ de diagnostic dupliqué.")
        return dict(pairs)

    require(len(raw) <= 1024 and key in APPS, "Diagnostic invalide.")
    request_data = json.loads(raw, object_pairs_hook=fields)
    require(isinstance(request_data, dict) and request_data.get("app") == key, "Produit différent.")
    tracking = set(request_data) != {"app"}
    if tracking:
        require(set(request_data) == {"app", "version", "job", "commit", "sha256"} and
                all(type(v) is str for v in request_data.values()) and
                re.fullmatch(r"[a-f0-9]{32}", request_data["job"]) and
                re.fullmatch(r"[a-f0-9]{64}", request_data["sha256"]) and
                re.fullmatch(r"\d{1,5}\.\d{1,5}\.\d{1,5}", request_data["version"]) and
                (request_data["commit"] == "v" + request_data["version"] if key in VERSION_TAGS else
                 re.fullmatch(r"[a-f0-9]{40}", request_data["commit"])), "Identité de diagnostic invalide.")
    reply = dict(request_data, state="unknown", verified=False, repairable=False,
                 message="Installation non confirmée. Aucune opération n’a été relancée.")
    try:
        if tracking:
            check_installer_release(key, request_data["version"], request_data["sha256"])
            if worker_running(key):
                return dict(reply, message="Une opération est encore en cours.")
        receipt = read_receipt(key, "batch.json")
        same_job = tracking and matches_job(receipt, request_data)
        if (same_job or not tracking) and pending_boot(receipt):
            return dict(reply, state="reboot", message="Redémarrez Windows pour terminer l’installation.")
        program = program_path(key)
        before = digest(program)
        registered = repair_registration(key, program)
        disk = (product_version(program) if key == "rustapps" else disk_version(key)) if before else None
        info = status(key)
        active = (info.get("instance") or {}).get("version")
        for value in (disk, registered, active):
            require(value is None or (type(value) is str and re.fullmatch(r"[0-9]{1,5}(?:\.[0-9]{1,5}){2,3}", value)),
                    "Version locale invalide.")
        reply.update(disk_version=disk, active_version=active, registered_version=registered, before=before or "0" * 64,
                     running=info["running"])
        installed = read_receipt(key, "installed.json")
        health = local_health(key, program, before, registered, disk, installed)
        blocked = occupied(health["files"])
        if blocked is not None:
            reply["blocked"] = blocked
        if worker_running(key):
            return dict(reply, message="Une opération est encore en cours.")
        if (not tracking and key in REPAIR_MSI and FROZEN and health["missing"]
                and not health["changed"] and not health["invalid_version"]
                and program == APPS[key].target / APPS[key].exe and not info["running"] and blocked is False):
            reply["repairable"] = registered == rustify_msi().installed_version(MSI[key])
        reply["issues"] = ([f"missing:{name}" for name in health["missing"]] +
                           [f"changed:{name}" for name in health["changed"]])
        if health["invalid_version"]:
            reply["issues"].append("version")
        # Un état manuel signale une vérification à terminer. Il ne valide aucun paquet
        # et ne permet jamais de reprendre automatiquement un MSI dont le reçu a disparu.
        if tracking:
            reply["state"] = "manual"
            expected = request_data["version"]
            if same_job and receipt.get("state") in ("checking", "waiting", "downloading", "paused", "error") and not (
                    receipt.get("reboot_required") or worker_running(key)):
                if receipt["state"] == "error" or (
                        (not before and not registered) or
                        (disk in (registered, f"{registered}.0") and registered and
                         tuple(map(int, registered.split("."))) < tuple(map(int, expected.split("."))))):
                    return dict(reply, state="error", retryable=receipt["state"] in ("paused", "downloading"),
                                message="Installation interrompue. Vérifiez la publication avant de réessayer.")
        else:
            expected = registered
        if health["changed"]:
            return dict(reply, message="Un composant diffère du dernier contrôle. Vérifiez la protection de Windows.")
        if health["missing"]:
            note = f"{len(health['missing'])} fichier(s) manquant(s)."
            if info["running"]:
                note += " Quittez normalement cette application avant toute réparation."
            elif reply["repairable"]:
                note += " Vous pouvez vérifier la disponibilité du MSI de cette version."
            return dict(reply, message=note)
        if not (before and registered and registered == expected and disk in (expected, expected + ".0")):
            return dict(reply, message="Programme absent ou version différente de celle enregistrée par Windows.")
        if tracking and (not same_job or installed.get("job") != request_data["job"]
                         or installed.get("commit") != request_data["commit"]
                         or installed.get("asset_sha256") != request_data["sha256"]
                         or installed.get("version") != expected or worker_running(key)):
            return dict(reply, message="Version et fichiers présents, mais reçu incomplet. Vérifiez l’installation sans la relancer.")
        if key in REPAIR_MSI and program == APPS[key].target / APPS[key].exe and \
                rustify_msi().installed_version(MSI[key]) != registered:
            return dict(reply, message="Produit MSI non confirmé par Windows.")
        verified = installed.get("version") == expected and installed.get("sha256") == before
        if tracking and not verified:
            return reply
        message = "Version installée confirmée."
        if not verified:
            message += " Fichiers essentiels présents. Aucune empreinte de référence pour le programme."
        if active and active not in (expected, expected + ".0"):
            message += " Une autre version reste ouverte."
        elif info["running"] and not active:
            message += " Version de la session ouverte inconnue."
        return dict(reply, state="done", verified=verified, message=message)
    except (OSError, ValueError, KeyError, TypeError, RuntimeError, subprocess.SubprocessError):
        return reply


def main():
    if len(sys.argv) == 3 and sys.argv[2] == "--repair-plan":
        require(BATCH_ENV not in os.environ and not os.environ.get("RUSTPILOT_UPDATE_STARTUP")
                and json.loads(sys.stdin.buffer.read(1025)) == {"app": sys.argv[1]},
                "Demande de diagnostic invalide.")
        print(json.dumps(repair_plan(sys.argv[1])))
        return
    if len(sys.argv) == 3 and sys.argv[2] == "--control":
        require(BATCH_ENV not in os.environ and not os.environ.get("RUSTPILOT_UPDATE_STARTUP"),
                "Commande incompatible avec un lot.")
        print(json.dumps(submit_control(sys.argv[1], sys.stdin.buffer.read(1025))))
        return
    if len(sys.argv) == 3 and sys.argv[2] == "--diagnose":
        require(BATCH_ENV not in os.environ and not os.environ.get("RUSTPILOT_UPDATE_STARTUP"),
                "Diagnostic incompatible avec un lot.")
        print(json.dumps(diagnose(sys.argv[1], sys.stdin.buffer.read(1025))))
        return
    if sys.argv[1:] == ["--verify-self-copy"]:
        require(trusted_self_worker(copy_only=True), "Copie de l’assistant non reconnue.")
        print("OK")
        return
    if len(sys.argv) == 4 and sys.argv[2] == "--stop-confirmed":
        require(re.fullmatch(r"[1-9][0-9]{0,9}", sys.argv[3]), "Session de fermeture invalide.")
        print(json.dumps(stop_session(sys.argv[1], int(sys.argv[3]))))
        return
    if len(sys.argv) == 3 and sys.argv[1] == "--verify-official-only":
        print(json.dumps(verify_official_only(sys.argv[2])))
        return
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("app", choices=APPS)
    parser.add_argument("--check", action="store_true")
    parser.add_argument("--original", action="store_true")
    parser.add_argument("--install-closed", action="store_true")
    parser.add_argument("--verify-msi", nargs=2, metavar=("MSI", "SHA256"))
    args = parser.parse_args()
    if args.verify_msi:
        require(args.app == "rustapps" and not args.check and not args.original and not args.install_closed,
                "Demande non compatible.")
        print(json.dumps(verify_rustapps_file(Path(args.verify_msi[0]), args.verify_msi[1])))
        return
    if args.original:
        require(args.app in ORIGINALS and not args.check and not args.install_closed and
                BATCH_ENV not in os.environ and not os.environ.get("RUSTPILOT_UPDATE_STARTUP"),
                "Demande non compatible.")
        print(json.dumps(update_original(args.app)))
        return
    if args.install_closed:
        require(not args.check and BATCH_ENV not in os.environ and
                not os.environ.get("RUSTPILOT_UPDATE_STARTUP"), "Mode de mise à jour incompatible.")
        with locked(args.app):
            plan = fetch(args.app)
        require(not plan["running"], "Une application installée et fermée est nécessaire.")
        if plan["install"]:
            plan["repair_version"] = rustapps_repair_version(plan)
        os.environ["RUSTPILOT_CLOSED_ONLY"] = "1"
        reboot = apply(plan, lambda *args: None, threading.Event())
        with locked(args.app):
            result = fetch(args.app)
        require(result["installed"] == plan["commit"], "Installation non confirmée.")
        reply = dict(installed=True, app=args.app, version=plan["version"])
        if reboot:
            reply["reboot_required"] = True
        print(json.dumps(reply))
        return
    # Le justificatif du clic ne se propage ni aux autres commandes RustPilot
    # ni aux installateurs. Une entrée mal formée ne doit jamais ouvrir de fenêtre.
    batch = os.environ.pop(BATCH_ENV, None)
    if not args.check:
        try:
            if batch is not None:
                require(os.environ.get("RUSTPILOT_UPDATE_STARTUP") != "1",
                        "Un contrôle automatique ne peut pas confirmer une installation.")
                batch_update(args.app, batch)
            elif os.environ.get("RUSTPILOT_UPDATE_STARTUP") == "1":
                with locked(args.app, "startup.lock"):
                    startup(args.app)
            else:
                with locked(args.app, "offer.lock"):
                    window(args.app)
        except Busy:
            pass
        return
    with contextlib.nullcontext() if waiting(args.app) else locked(args.app):
        print(json.dumps(fetch(args.app), ensure_ascii=False))


if __name__ == "__main__":
    try:
        main()
    except Exception as error:
        sys.exit(str(error))
