# Docs index

Start here. The external v2.5 roadmap PDF is not in this repo;
the files below are the ratified record plus per-wave evidence.

## Ratified record

- [spec](spec.md) — language conformance surface.
- [project](project.md) — modules, build, test, stdlib (v1 manifest: `[project]` + optional `[dependencies]`).
- [package-manager](package-manager.md) — package model; `[package]` is the planned publish shape, not yet parsed (see its status note).
- [stability](stability.md), [deprecation](deprecation.md), [support](support.md) — policies. Section headers carry the approval status; anything marked PROPOSED is pending user approval.
- [release](release.md) — attestations, SBOM, reproducibility.
- [production-builds](production-builds.md) — offline/warm-cache builds.
- [ffi](ffi.md) — FFI allowlist, threat model (Toto programs run with process privileges; do not run untrusted programs).
- [gc](gc.md), [lsp](lsp.md), [fmt](fmt.md), [stdlib](stdlib.md), [versioning](versioning.md)

## Decisions and waves

- `decisions/` — ADRs D1–D8 as ratified.
- `phases/` — Phase 1–7 reports plus Enterprise Waves 0–4 (newest: [Wave 4 operations](phases/enterprise-wave-4-operations.md)).
- `spikes/` — spike reports (throwaway prototypes; not the production path).
