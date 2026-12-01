#!/usr/bin/env python3
"""Fetch the pinned PDFium build (ADR-0019) into app/resources/pdfium/.

PDFium build 7999 from the pdfium-binaries project, taken from the pinned pypdfium2 5.13.0 wheel
on PyPI (GitHub release downloads are not reachable from every build environment). Both the wheel
and the extracted library are checked against pinned SHA-256 hashes; any mismatch aborts.

Usage: python3 tools/fetch_pdfium.py [windows|linux]   (default: this machine)
"""
import hashlib
import io
import json
import os
import shutil
import sys
import urllib.request
import zipfile

VERSION = "5.13.0"
PINS = {
    "windows": {
        "wheel": f"pypdfium2-{VERSION}-py3-none-win_amd64.whl",
        "wheel_sha256": "47dcca2a8d507b5fd24f94c3c9d48fb379430f097bc20f01beff6c963ffbcedb",
        "member": "pypdfium2_raw/pdfium.dll",
        "lib": "pdfium.dll",
        "lib_sha256": "fb898a1f5ace57805834f390407500bdb6ef93eff326a252ad334a8aae809d8e",
        "licenses": "windows_x64",
    },
    "linux": {
        "wheel": f"pypdfium2-{VERSION}-py3-none-manylinux_2_17_x86_64.manylinux2014_x86_64.whl",
        "wheel_sha256": "81df25c1ab4c13ff773102d3cbea1967511d079123b067fc077bd0c4d57d91d8",
        "member": "pypdfium2_raw/libpdfium.so",
        "lib": "libpdfium.so",
        "lib_sha256": "224f8ece41f7e35891f11c10073b7b7062d7a18e9ef870586162a85c46130f7d",
        "licenses": "linux_x64",
    },
}
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEST = os.path.join(ROOT, "app", "resources", "pdfium")


def wheel_url(name: str) -> str:
    with urllib.request.urlopen(f"https://pypi.org/pypi/pypdfium2/{VERSION}/json", timeout=60) as r:
        meta = json.load(r)
    for f in meta["urls"]:
        if f["filename"] == name:
            return f["url"]
    raise SystemExit(f"{name} is not on PyPI")


def main() -> None:
    target = sys.argv[1] if len(sys.argv) > 1 else ("windows" if os.name == "nt" else "linux")
    pin = PINS[target]
    lib_path = os.path.join(DEST, pin["lib"])
    if os.path.exists(lib_path) and hashlib.sha256(open(lib_path, "rb").read()).hexdigest() == pin["lib_sha256"]:
        print(f"{pin['lib']} already present and verified")
        return
    cache = os.environ.get("PDFIUM_WHEEL")  # optional pre-downloaded wheel
    data = open(cache, "rb").read() if cache else urllib.request.urlopen(wheel_url(pin["wheel"]), timeout=300).read()
    if hashlib.sha256(data).hexdigest() != pin["wheel_sha256"]:
        raise SystemExit("wheel hash mismatch: refusing to use it")
    z = zipfile.ZipFile(io.BytesIO(data))
    lib = z.read(pin["member"])
    if hashlib.sha256(lib).hexdigest() != pin["lib_sha256"]:
        raise SystemExit("library hash mismatch: refusing to use it")
    shutil.rmtree(DEST, ignore_errors=True)
    os.makedirs(os.path.join(DEST, "licenses"))
    with open(lib_path, "wb") as f:
        f.write(lib)
    prefix = f"pypdfium2-{VERSION}.dist-info/licenses/"
    for n in z.namelist():
        if n.startswith(prefix + "LICENSES/") or n.startswith(prefix + f"data/{pin['licenses']}/BUILD_LICENSES/"):
            with open(os.path.join(DEST, "licenses", os.path.basename(n)), "wb") as f:
                f.write(z.read(n))
    with open(os.path.join(DEST, "VERSION.txt"), "w") as f:
        f.write(f"PDFium build 7999 (pdfium-binaries) via pypdfium2 {VERSION}\n{pin['lib']} sha256 {pin['lib_sha256']}\n")
    print(f"installed {lib_path}")


if __name__ == "__main__":
    main()
