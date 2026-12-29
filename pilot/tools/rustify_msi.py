"""Lecture seule des MSI RustIfy et RustApps, sans session d'installation Windows."""
import ctypes as ct
import hashlib
import contextlib
import os
import re
import stat
from ctypes import wintypes as w

LIMIT = 160 * 1024**2
FILES = ("projectM-4.dll", "RustIfy.exe")
SUMS = "SHA256SUMS.txt"
_RUSTAPPS_COMMON = {
    "DesktopExe": "RustApps.exe",
    "CliExe": "rustapps-cli.exe",
    "UpdateScript": "self-update.ps1",
    "PilotExe": "rustpilot.exe",
    "PilotWorker": "RustApps-Update.exe",
    "PilotNotices": "Python-Tcl-Tk.txt",
}


def rustapps_files(version):
    """Inventaire WiX déterminé par la version vérifiée, jamais par les noms du cabinet."""
    if not isinstance(version, str) or not re.fullmatch(r"(?:0|[1-9][0-9]*)(?:\.(?:0|[1-9][0-9]*)){2}", version):
        raise RuntimeError("Version MSI RustApps incorrecte.")
    if tuple(map(int, version.split("."))) >= (1, 2, 11):
        return dict(_RUSTAPPS_COMMON, RustAppsLicense="LICENSE.txt")
    return dict(_RUSTAPPS_COMMON, WebViewInstaller="MicrosoftEdgeWebview2Setup.exe")


def _function(dll, name, *types):
    func = getattr(dll, name)
    func.argtypes = types
    func.restype = w.UINT
    return func


def _check(status):
    if status:
        raise RuntimeError(f"Lecture Windows Installer impossible ({status}).")


def installed_version(upgrade):
    """Interroger le code de mise à niveau, indépendant de la version."""
    msi = ct.WinDLL("msi.dll", winmode=0x800)
    related = _function(msi, "MsiEnumRelatedProductsW", w.LPCWSTR, w.DWORD, w.DWORD, w.LPWSTR)
    info = _function(msi, "MsiGetProductInfoW", w.LPCWSTR, w.LPCWSTR, w.LPWSTR, w.LPDWORD)
    product = ct.create_unicode_buffer(39)
    status = related("{" + upgrade + "}", 0, 0, product)
    if status == 259:  # ERROR_NO_MORE_ITEMS
        return None
    _check(status)
    version = ct.create_unicode_buffer(64)
    size = w.DWORD(len(version))
    _check(info(product, "VersionString", version, ct.byref(size)))
    if related("{" + upgrade + "}", 0, 1, product) != 259:
        raise RuntimeError("Plusieurs installations MSI du même produit détectées.")
    return version.value


def _rustapps_streams(names):
    # L'API Windows Installer expose la signature Authenticode dans _Streams.
    # Sa validité est contrôlée séparément sur le MSI complet avec Windows.
    required = {"cab1.cab", "Icon.RustAppsIcon", "\x05SummaryInformation"}
    signature = "\x05DigitalSignature"
    extended = "\x05MsiDigitalSignatureEx"
    streams = set(names)
    if len(names) != len(streams) or streams not in (
            required, required | {signature}, required | {signature, extended}):
        raise RuntimeError("Flux MSI RustApps inattendu.")


def _rustapps_layout(msi, rows, version):
    """Refuser les fichiers externes et toute divergence entre le MSI et le cabinet."""
    get_text = _function(msi, "MsiRecordGetStringW", w.UINT, w.UINT, w.LPWSTR, w.LPDWORD)
    number = _function(msi, "MsiRecordGetInteger", w.UINT, w.UINT)

    def text(row, column):
        buf = ct.create_unicode_buffer(256)
        length = w.DWORD(len(buf))
        _check(get_text(row, column, buf, ct.byref(length)))
        return buf.value

    files = rustapps_files(version)
    declared = [text(row, 1) for row in rows("SELECT `Value` FROM `Property` WHERE `Property`='ProductVersion'", 1)]
    if declared != [version]:
        raise RuntimeError("Version MSI RustApps différente du plan.")
    media = [(number(r, 1), number(r, 2), text(r, 3)) for r in
             rows("SELECT `DiskId`, `LastSequence`, `Cabinet` FROM `Media`", 1)]
    if media != [(1, len(files), "#cab1.cab")]:
        raise RuntimeError("Support MSI RustApps inattendu.")
    _rustapps_streams([text(row, 1) for row in rows("SELECT `Name` FROM `_Streams`", 5)])
    if list(rows("SELECT `Name` FROM `_Tables` WHERE `Name`='CustomAction'", 1)):
        raise RuntimeError("Action personnalisée MSI interdite.")
    sizes = {}
    sequences = set()
    sql = "SELECT `File`, `FileName`, `FileSize`, `Attributes`, `Sequence` FROM `File`"
    for row in rows(sql, len(files)):
        name, size = text(row, 1), number(row, 3)
        if (name in sizes or files.get(name) != text(row, 2).split("|")[-1]
                or not 0 < size <= LIMIT or number(row, 4) & 0x2000):  # msidbFileAttributesNoncompressed
            raise RuntimeError("Fichier MSI RustApps inattendu.")
        sizes[name] = size
        sequences.add(number(row, 5))
    if sequences != set(range(1, len(files) + 1)) or sum(sizes.values()) > LIMIT:
        raise RuntimeError("Inventaire MSI RustApps incomplet ou trop volumineux.")
    return sizes


def _cabinet(path, target, *, rustapps_version=None):
    msi = ct.WinDLL("msi.dll", winmode=0x800)
    close = _function(msi, "MsiCloseHandle", w.UINT)
    open_db = _function(msi, "MsiOpenDatabaseW", w.LPCWSTR, w.LPCWSTR, w.LPDWORD)
    query = _function(msi, "MsiDatabaseOpenViewW", w.UINT, w.LPCWSTR, w.LPDWORD)
    execute = _function(msi, "MsiViewExecute", w.UINT, w.UINT)
    fetch = _function(msi, "MsiViewFetch", w.UINT, w.LPDWORD)
    read = _function(msi, "MsiRecordReadStream", w.UINT, w.UINT, ct.c_void_p, w.LPDWORD)
    with contextlib.ExitStack() as stack:
        def handle(fn, *args):
            out = w.DWORD()
            _check(fn(*args, ct.byref(out)))
            stack.callback(close, out.value)
            return out.value

        db = handle(open_db, str(path.absolute()), None)  # MSIDBOPEN_READONLY

        def rows(sql, limit):
            view = handle(query, db, sql)
            _check(execute(view, 0))
            for index in range(limit + 1):
                record = w.DWORD()
                code = fetch(view, ct.byref(record))
                if code == 259:  # ERROR_NO_MORE_ITEMS
                    return
                _check(code)
                stack.callback(close, record.value)
                if index == limit:
                    raise RuntimeError("Table MSI plus longue que prévu.")
                yield record.value

        sizes = _rustapps_layout(msi, rows, rustapps_version) if rustapps_version is not None else None
        sql = "SELECT `Data` FROM `_Streams`"
        where = " WHERE Name='cab1.cab'" if sizes is not None else " WHERE Name='rustify.cab' OR Name='cab1.cab'"
        view = handle(query, db, sql + where)
        _check(execute(view, 0))
        record = handle(fetch, view)
        buf = ct.create_string_buffer(65536)
        with target.open("xb") as file:
            while True:
                count = w.DWORD(len(buf))
                _check(read(record, 1, buf, ct.byref(count)))
                if file.tell() + count.value > LIMIT:
                    raise RuntimeError("Archive MSI trop volumineuse.")
                file.write(buf.raw[:count.value])
                if count.value != len(buf):
                    break
        return sizes


def _extract(cabinet, *, sizes=None, names=None):
    """Les chemins de destination sont tous prédéfinis, jamais dérivés de l'archive."""
    class Entry(ct.Structure):
        _fields_ = [("name", w.LPCWSTR), ("size", w.DWORD), ("error", w.DWORD),
                    ("date", w.WORD), ("time", w.WORD), ("attr", w.WORD), ("path", w.WCHAR * 260)]

    callback = ct.WINFUNCTYPE(w.UINT, ct.c_void_p, w.UINT, ct.c_void_p, ct.c_void_p)
    iterate = _function(ct.WinDLL("setupapi.dll", winmode=0x800), "SetupIterateCabinetW",
                        w.LPCWSTR, w.DWORD, callback, ct.c_void_p)
    if names is None and sizes is None:
        names = {"RustIfyExe": "RustIfy.exe"}
        for name in ("projectM-4.dll", SUMS):
            names["F_" + hashlib.sha256(name.encode()).hexdigest()[:24]] = name
    elif not names or not sizes or names.keys() != sizes.keys():
        raise RuntimeError("Inventaire du cabinet RustApps incohérent.")
    seen = set()
    errors = []

    @callback
    def select(_, event, data, extra):
        try:
            if event == 0x11:  # SPFILENOTIFY_FILEINCABINET
                entry = ct.cast(data, ct.POINTER(Entry)).contents
                name = names.get(entry.name)
                if sizes is not None and (not name or sizes[entry.name] != entry.size or
                                          entry.attr & (stat.FILE_ATTRIBUTE_DIRECTORY | stat.FILE_ATTRIBUTE_REPARSE_POINT)):
                    raise ValueError("Entrée de cabinet RustApps inattendue.")
                if not name:
                    return 2  # FILEOP_SKIP
                dest = cabinet.parent / name
                if name in seen or not 0 < entry.size <= LIMIT or os.path.lexists(dest):
                    raise ValueError("Fichier dupliqué ou taille non autorisée.")
                seen.add(name)
                entry.path = str(dest)
                return 1  # FILEOP_DOIT
            if event in (0x10, 0x13):  # CABINETINFO, FILEEXTRACTED
                return 0
            raise ValueError("Archive fractionnée ou notification non reconnue.")
        except Exception as exc:
            errors.append(exc)
            return 0 if event == 0x11 else 13

    if not iterate(str(cabinet), 0, select, None) or errors or seen != set(names.values()):
        raise RuntimeError("Extraction des fichiers MSI incomplète.")


def _plain(path, *, folder=False):
    if (not path.is_absolute() or len(path.drive) != 2 or ":" in str(path)[2:]
            or ".." in path.parts):
        raise RuntimeError("Chemin de contrôle MSI incorrect.")
    for part in (path, *path.parents):
        if part.lstat().st_file_attributes & stat.FILE_ATTRIBUTE_REPARSE_POINT:
            raise RuntimeError("Chemin de contrôle MSI redirigé.")
    info = path.lstat()
    if folder:
        if not stat.S_ISDIR(info.st_mode):
            raise RuntimeError("Dossier d’extraction incorrect.")
    elif not stat.S_ISREG(info.st_mode) or info.st_nlink != 1 or not 0 < info.st_size <= LIMIT:
        raise RuntimeError("Fichier de contrôle MSI incorrect.")
    return info


def extract_rustapps(path, directory, version):
    """Le MSI reste verrouillé par l'appelant, qui fournit un dossier temporaire vide."""
    directory = directory.absolute()
    _plain(path)
    _plain(directory, folder=True)
    if any(directory.iterdir()):
        raise RuntimeError("Le dossier d’extraction doit être vide.")
    cabinet = directory / "cab1.cab"
    files = rustapps_files(version)
    sizes = _cabinet(path, cabinet, rustapps_version=version)
    original = _plain(cabinet)
    _extract(cabinet, sizes=sizes, names=files)
    if not os.path.samestat(original, _plain(cabinet)):
        raise RuntimeError("Le cabinet MSI a changé.")
    cabinet.unlink()
    paths = {name: directory / name for name in files.values()}
    if {p.name for p in directory.iterdir()} != paths.keys():
        raise RuntimeError("Inventaire extrait de RustApps incorrect.")
    for key, name in files.items():
        if _plain(paths[name]).st_size != sizes[key]:
            raise RuntimeError("Taille du fichier extrait incorrecte.")
    return paths


def extract(path):
    directory = path.parent / "payload"
    directory.mkdir()
    cab = directory / "rustify.cab"
    _cabinet(path, cab)
    _extract(cab)
    manifest = directory / SUMS
    if manifest.stat().st_size > 1024 * 1024:
        raise RuntimeError("Manifeste RustIfy incorrect.")
    entries = manifest.read_text("utf-8").splitlines()
    verified = {}
    for name in FILES:
        src = directory / name
        matches = [line for line in entries if line.endswith("  " + name)]
        with src.open("rb") as file:
            checksum = hashlib.file_digest(file, "sha256").hexdigest()
        if matches != [f"{checksum}  {name}"]:
            raise RuntimeError(f"Empreinte invalide pour {name}.")
        verified[src] = checksum
    return verified
