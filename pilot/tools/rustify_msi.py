"""Lecture seule des fichiers RustIfy dans le MSI, sans session d'installation Windows."""
import ctypes as ct
import hashlib
import contextlib
from ctypes import wintypes as w

LIMIT = 160 * 1024**2
FILES = ("projectM-4.dll", "RustIfy.exe")
SUMS = "SHA256SUMS.txt"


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


def _cabinet(path, target):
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
        sql = "SELECT `Data` FROM `_Streams`"
        view = handle(query, db, sql + " WHERE Name='rustify.cab' OR Name='cab1.cab'")
        _check(execute(view, 0))
        record = handle(fetch, view)
        buf = ct.create_string_buffer(65536)
        with target.open("xb") as file:
            while True:
                count = w.DWORD(len(buf))
                _check(read(record, 1, buf, ct.byref(count)))
                if file.tell() + count.value > LIMIT:
                    raise RuntimeError("Archive RustIfy trop volumineuse.")
                file.write(buf.raw[:count.value])
                if count.value != len(buf):
                    break


def _extract(cabinet):
    """Les chemins de destination sont tous prédéfinis, jamais dérivés de l'archive."""
    class Entry(ct.Structure):
        _fields_ = [("name", w.LPCWSTR), ("size", w.DWORD), ("error", w.DWORD),
                    ("date", w.WORD), ("time", w.WORD), ("attr", w.WORD), ("path", w.WCHAR * 260)]

    callback = ct.WINFUNCTYPE(w.UINT, ct.c_void_p, w.UINT, ct.c_void_p, ct.c_void_p)
    iterate = _function(ct.WinDLL("setupapi.dll", winmode=0x800), "SetupIterateCabinetW",
                        w.LPCWSTR, w.DWORD, callback, ct.c_void_p)
    names = {"RustIfyExe": "RustIfy.exe"}
    for name in ("projectM-4.dll", SUMS):
        names["F_" + hashlib.sha256(name.encode()).hexdigest()[:24]] = name
    seen = set()
    errors = []

    @callback
    def select(_, event, data, extra):
        try:
            if event == 0x11:  # SPFILENOTIFY_FILEINCABINET
                entry = ct.cast(data, ct.POINTER(Entry)).contents
                name = names.get(entry.name)
                if not name:
                    return 2  # FILEOP_SKIP
                dest = cabinet.parent / name
                if name in seen or not 0 < entry.size <= LIMIT or dest.exists():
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
        raise RuntimeError("Extraction des fichiers RustIfy incomplète.")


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
