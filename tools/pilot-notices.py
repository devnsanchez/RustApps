"""Keep the licence text from the exact Python and Tk distribution used for packaging."""
from pathlib import Path
import sys
import zipfile

root = Path(sys.base_prefix)
tcl = root / "tcl"
licences = {"Python": (root / "LICENSE.txt").read_bytes()}
for lib in ["tcl", "tk"]:
    for source in tcl.glob(f"{lib}*/license.terms"):
        licences[lib] = source.read_bytes()
    for archive in tcl.glob(f"lib{lib}*.zip"):
        with zipfile.ZipFile(archive) as handle:
            licences[lib] = handle.read(f"{lib}_library/license.terms")
    if len(licences.get(lib, b"")) < 1024:
        raise ValueError(lib)
Path(sys.argv[1]).write_bytes(b"\n\n".join(k.encode()+b"\n"+v for k,v in licences.items()))
