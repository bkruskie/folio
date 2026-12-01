# ADR-0022: llama-server built from a pinned source commit, verified before every launch

- **Status:** recommended-pending-approval
- **Source:** M4 implementation (T4.2); refines ADR-0011
- **Closes:** -

## Context

ADR-0011 calls for a pinned llama-server release with a recorded hash. Official release downloads come from GitHub, which is not reachable from every build environment, and a downloaded binary's provenance can only be checked against the hash we record ourselves.

## Decision

Build `llama-server` from llama.cpp commit 0c1e57098, as vendored in the llama-cpp-python 0.3.36 source release on PyPI (archive SHA-256 pinned in tools/build_llama_server.py), in CI on each platform. Portable build: one CPU library per instruction-set level, picked at start-up (like the official releases); no HTTPS client (models are local files). The build records every shipped file's SHA-256 in a manifest that is compiled into Folio; before every launch all files are re-hashed and any changed, missing or extra file refuses the launch (no retry). Launch: 127.0.0.1, fresh random port and 256-bit key per launch (key passed by environment, not command line), -np 1, no web UI, cleared environment (llama-server reads LLAMA_ARG_* variables). Folio talks to it with a minimal built-in HTTP/1.1 client that can only connect to 127.0.0.1 and can cancel a request by closing its socket from another thread (which also tells the server to stop generating). On Linux, supervised and limited children get the kernel parent-death signal (prctl PR_SET_PDEATHSIG) so they die with Folio, the counterpart of the Windows Job Object's kill-on-close; this adds a second small documented unsafe module (runtime/src/pdeath.rs) beside ADR-0021's.

## Alternatives considered

Official release binaries (GitHub; same pin-and-verify, but not fetchable here); linking llama.cpp into the app (rejected in ADR-0011).

## Consequences

Reproducible from source; a replaced or planted library never runs. Building takes ~20-40 min on CI runners (cached by script hash). Updating llama.cpp means changing two pins and rebuilding.

## Amendment 1 (13 Nov 2026): the GPU backend is built in

**Why:** Stage 1 assumed a machine without a dedicated GPU. The owner's machine has an NVIDIA GeForce RTX 4090 Laptop GPU (16 GB), and on the CPU-only build a real model ran hot and never finished an answer.

**Decision:** The portable build also carries llama.cpp's **Vulkan** backend (`-DGGML_VULKAN=ON`), as a plug-in library loaded at start-up like the CPU libraries. A machine with a Vulkan driver and a capable GPU runs models there; a machine without one loads no GPU backend and runs on the CPU exactly as before (checked: the backend loads, finds no device, and the server answers on the CPU). The server's own defaults place layers: `-ngl auto` with `--fit on` puts as much of the model on the GPU as fits, with a 1 GB margin. Folio passes no GPU options of its own.

**Truthful placement:** the server runs at log verbosity 4, which adds the library's load report (device used, layers on the GPU, weights per device; never prompts, which the log-scan security test checks). Model Center reads that report and says where the model is ("On the GPU: … · all 37 layers", "… 20 of 37 layers (the rest on the processor)", or "On the processor").

**Build requirements:** the Vulkan headers and the glslc shader compiler at build time only (Windows: LunarG Vulkan SDK 1.4.313.2, installed silently in CI as llama.cpp's own release pipeline does; Linux: libvulkan-dev, glslc, spirv-headers). At run time Vulkan comes from the GPU driver; nothing extra ships.

**Alternatives:** CUDA (NVIDIA only, ships several hundred MB of NVIDIA libraries and needs the CUDA toolkit in CI; somewhat faster on NVIDIA) — kept as a later option if measured Vulkan speed on the owner's machine is not enough. A separate GPU build chosen at run time — unnecessary, since the backend is already a plug-in.

**Not yet verified:** the GPU path itself, which needs a real GPU (CI runners have none, and the software Vulkan device is skipped by design). The owner's machine is the check.
