#!/usr/bin/env python3
"""Build the pinned local inference server (llama-server) into app/resources/llama/.

Source pin: llama.cpp commit 0c1e57098, as vendored in the llama-cpp-python 0.3.36 source
release on PyPI (GitHub downloads are not reachable from every build environment). The source
archive is checked against a pinned SHA-256; any mismatch aborts. Only the `llama-server` target
is built: no network client (LLAMA_OPENSSL off; models are local files only), portable instruction
set by default. The portable build also carries the Vulkan GPU backend (ADR-0022 amendment, 13 Nov:
the owner's machine has an RTX 4090 Laptop GPU): like the CPU libraries it is a plug-in loaded at
start-up, so a machine with a Vulkan driver and a capable GPU runs models there, and any other
machine runs them on the CPU exactly as before. Building it needs the Vulkan headers and the
glslc shader compiler (the Vulkan SDK on Windows; libvulkan-dev and glslc on Linux).

Every shipped file's SHA-256 is written to `llama/manifest.json`. The app re-hashes them before
every launch and refuses to start the server on a mismatch (T4.2), so a replaced or damaged server
never runs. The default build is portable: one CPU library per instruction-set level, picked at
start-up (as in the official llama.cpp releases).

Usage: python3 tools/build_llama_server.py [--native] [--cpu-only]
  --native     tune for this machine's CPU (faster, not portable; for local testing only)
  --cpu-only   leave out the GPU backend
Env: LLAMA_SDIST=<path>  use an already-downloaded source archive (still hash-checked)
"""
import hashlib
import json
import re
import os
import shutil
import subprocess
import sys
import tarfile
import tempfile
import urllib.request

PACKAGE = "llama-cpp-python"
VERSION = "0.3.36"
SDIST = f"llama_cpp_python-{VERSION}.tar.gz"
SDIST_SHA256 = "832db0699007f1be95a7e41ef12e88926b02ba836461e36a36372db2760c1a2e"
LLAMA_COMMIT = "0c1e57098"
ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
DEST = os.path.join(ROOT, "app", "resources", "llama")
EXE = "llama-server.exe" if os.name == "nt" else "llama-server"


def sha256(path: str) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for chunk in iter(lambda: f.read(1 << 20), b""):
            h.update(chunk)
    return h.hexdigest()


def sdist_url() -> str:
    with urllib.request.urlopen(f"https://pypi.org/pypi/{PACKAGE}/{VERSION}/json", timeout=60) as r:
        meta = json.load(r)
    for f in meta["urls"]:
        if f["filename"] == SDIST:
            return f["url"]
    raise SystemExit(f"{SDIST} is not on PyPI")


def safe_extract(tar: tarfile.TarFile, dest: str) -> None:
    root = os.path.realpath(dest)
    for m in tar.getmembers():
        target = os.path.realpath(os.path.join(dest, m.name))
        if not target.startswith(root + os.sep) or m.issym() or m.islnk() or m.isdev():
            if m.issym() or m.islnk():
                continue  # links are not needed to build the server
            raise SystemExit(f"unsafe path in source archive: {m.name}")
        tar.extract(m, dest, filter="data")


def shipped_names(names: list) -> list:
    """The files the server needs. On Linux each shared library appears three times (libX.so ->
    libX.so.0 -> libX.so.0.5.0); only the name the loader asks for (the soname, libX.so.0) is
    shipped, or the plain .so when there is no versioned name (the CPU modules)."""
    keep = []
    for f in names:
        if f == EXE or f.endswith(".dll"):
            keep.append(f)
        elif re.search(r"\.so\.\d+$", f):
            keep.append(f)  # soname
        elif f.endswith(".so") and not any(n.startswith(f + ".") for n in names):
            keep.append(f)  # unversioned module (dlopen'ed by name)
    return sorted(keep)


def main() -> None:
    native = "--native" in sys.argv[1:]
    gpu = None if native or "--cpu-only" in sys.argv[1:] else "vulkan"
    manifest_path = os.path.join(DEST, "manifest.json")
    exe_path = os.path.join(DEST, EXE)
    if os.path.exists(manifest_path) and os.path.exists(exe_path):
        m = json.load(open(manifest_path))
        if m.get("llama_commit") == LLAMA_COMMIT and m.get("sha256") == sha256(exe_path) and m.get("native") == native and m.get("gpu") == gpu:
            print(f"{EXE} already built from {LLAMA_COMMIT} and verified")
            return
    keep_build = os.environ.get("LLAMA_BUILD_DIR")  # reuse a build folder (CI cache)
    work = keep_build or tempfile.mkdtemp(prefix="bp-llama-")
    os.makedirs(work, exist_ok=True)
    try:
        archive = os.environ.get("LLAMA_SDIST")
        if not archive:
            archive = os.path.join(work, SDIST)
            with urllib.request.urlopen(sdist_url(), timeout=600) as r, open(archive, "wb") as out:
                shutil.copyfileobj(r, out)
        if sha256(archive) != SDIST_SHA256:
            raise SystemExit(f"{SDIST}: SHA-256 mismatch, refusing to build")
        if not os.path.isdir(os.path.join(work, f"llama_cpp_python-{VERSION}")):
            with tarfile.open(archive) as tar:
                safe_extract(tar, work)
        src = os.path.join(work, f"llama_cpp_python-{VERSION}", "vendor", "llama.cpp")
        build = os.path.join(work, "build")
        cfg = [
            "cmake", "-S", src, "-B", build, "-DCMAKE_BUILD_TYPE=Release",
            "-DLLAMA_BUILD_TESTS=OFF", "-DLLAMA_BUILD_EXAMPLES=OFF",
            "-DLLAMA_BUILD_TOOLS=ON", "-DLLAMA_BUILD_SERVER=ON", "-DLLAMA_OPENSSL=OFF",
            # No network during the build: the server's web UI is not used (--no-webui), so do not
            # build it or fetch a prebuilt copy from Hugging Face.
            "-DLLAMA_BUILD_UI=OFF", "-DLLAMA_USE_PREBUILT_UI=OFF",
        ]
        if native:
            cfg += ["-DBUILD_SHARED_LIBS=OFF", "-DGGML_NATIVE=ON"]
        else:
            # Portable: like the official releases, one CPU library per instruction-set level, chosen
            # at start-up for the machine it runs on. No minimum beyond x86-64 is assumed.
            cfg += ["-DBUILD_SHARED_LIBS=ON", "-DGGML_NATIVE=OFF", "-DGGML_BACKEND_DL=ON",
                    "-DGGML_CPU_ALL_VARIANTS=ON", "-DCMAKE_BUILD_WITH_INSTALL_RPATH=ON",
                    "-DCMAKE_INSTALL_RPATH=$ORIGIN"]
        if gpu == "vulkan":
            cfg += ["-DGGML_VULKAN=ON"]
        if os.name != "nt" and shutil.which("ninja"):
            cfg += ["-G", "Ninja"]
        subprocess.run(cfg, check=True)
        jobs = str(os.cpu_count() or 2)
        # With dynamic backends, ggml depends on every CPU variant (and the GPU backend), so this
        # builds them too.
        subprocess.run(["cmake", "--build", build, "--config", "Release", "--target", "llama-server", "-j", jobs], check=True)
        bindir = None
        for d, _, files in os.walk(os.path.join(build, "bin")):
            if EXE in files:
                bindir = d
        if not bindir:
            raise SystemExit(f"{EXE} was not produced")
        shutil.rmtree(DEST, ignore_errors=True)
        os.makedirs(DEST)
        shipped = shipped_names(os.listdir(bindir))
        for f in shipped:
            shutil.copy2(os.path.join(bindir, f), os.path.join(DEST, f), follow_symlinks=True)
        shutil.copy2(os.path.join(src, "LICENSE"), os.path.join(DEST, "LICENSE-llama.cpp"))
        manifest = {
            "name": "llama-server",
            "source": f"{PACKAGE} {VERSION} sdist (PyPI)",
            "source_sha256": SDIST_SHA256,
            "llama_commit": LLAMA_COMMIT,
            "native": native,
            "gpu": gpu,
            "sha256": sha256(exe_path),
            "files": {f: sha256(os.path.join(DEST, f)) for f in shipped},
        }
        with open(manifest_path, "w") as f:
            json.dump(manifest, f, indent=2)
            f.write("\n")
        print(json.dumps(manifest, indent=2))
    finally:
        if not keep_build:
            shutil.rmtree(work, ignore_errors=True)


if __name__ == "__main__":
    main()
