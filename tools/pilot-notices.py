"""Collect notices for the existing Python-Tcl-Tk.txt entry in the RustApps MSI."""
from importlib.metadata import distribution
from pathlib import Path
import sys
import zipfile

root = Path(sys.base_prefix)
tcl = root / "tcl"
licences = {"Python": (root / "LICENSE.txt").read_bytes()}
for lib in ["tcl", "tk"]:
    for source in sorted(tcl.glob(f"{lib}*/license.terms")):
        licences[lib] = source.read_bytes()
    for archive in sorted(tcl.glob(f"lib{lib}*.zip")):
        with zipfile.ZipFile(archive) as handle:
            licences[lib] = handle.read(f"{lib}_library/license.terms")
    if len(licences.get(lib, b"")) < 1024:
        raise ValueError(lib)

# Use the exact bootloader terms shipped by the pinned PyInstaller wheel.
installer = distribution("pyinstaller")
terms = [file for file in installer.files or ()
         if file.match("*.dist-info/licenses/COPYING.txt")]
if len(terms) != 1:
    raise ValueError("PyInstaller COPYING.txt")
bootloader = terms[0].locate().read_bytes()
if b"Bootloader Exception" not in bootloader:
    raise ValueError("PyInstaller Bootloader Exception")
licences[f"PyInstaller {installer.version}"] = bootloader

project = Path(__file__).resolve().parents[1]
for name in ("LICENSE", "THIRD_PARTY.md", "assets/LUCIDE-LICENSE.txt", "assets/suite/README.md"):
    licences[f"RustApps / {name}"] = (project / name).read_bytes()

for title, text in licences.items():
    if not text.strip():
        raise ValueError(title)
Path(sys.argv[1]).write_bytes(b"\n\n".join(title.encode() + b"\n" + text for title, text in licences.items()))
