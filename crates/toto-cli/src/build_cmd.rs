//! `toto build` and `toto test` (Phase 5, Stage 1).
//!
//! `toto build [--release]` compiles the project to a standalone
//! executable: load + check the merged project, lower to MIR, emit a
//! Cranelift object, generate a shim crate that links the object
//! against the `toto-jit` runtime helpers, and drive the link with a
//! nested `cargo build`. The binary embeds its sources and re-resolves
//! them at startup (structs, display names, panic rendering); only
//! machine code is ahead-of-time.
//!
//! `toto test` runs every `tests/*.gzv` through the same load + check
//! + execute path as `toto run` and reports pass/fail per test.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

use super::manifest::{Manifest, find_root, read_manifest};
use super::packages::{Cache, ensure};
use toto_compiler::project::DepEntry;

/// Resolve the project root from the working directory.
fn project_root() -> Result<(PathBuf, Manifest), ExitCode> {
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    project_root_for(&cwd)
}

pub(crate) fn project_root_for(dir: &Path) -> Result<(PathBuf, Manifest), ExitCode> {
    let manifest_path = find_root(dir).ok_or_else(|| {
        eprintln!("toto: no toto.toml found (run from inside a project)");
        ExitCode::from(3)
    })?;
    let root = manifest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    let manifest = read_manifest(&manifest_path).map_err(|e| {
        eprintln!("{}", e.message);
        ExitCode::from(3)
    })?;
    Ok((root, manifest))
}

/// Dependency directory strings for the containment exemption in
/// [`read_source`]: the loader addresses package files as
/// `{dir}/{rest}`, so an exact-prefix match is the same identity
/// the loader itself uses.
pub(crate) fn dep_dirs(entries: &[DepEntry]) -> Vec<String> {
    // Same normal form the loader uses for `dep_path`, so a path
    // dependency like `../leftpad` (dir stored with `..`) still
    // prefix-matches its resolved files.
    entries
        .iter()
        .map(|e| toto_compiler::project::normalize(&e.dir))
        .collect()
}

/// Lexical root-escape check for a loader-resolved display path:
/// a `..` segment escapes the anchored tree (`normalize` only emits
/// one when the import climbs above the entry tree, so presence is
/// the escape signal). Absolute paths are NOT rejected here — the
/// symlink-aware canonical check below decides those (an absolute
/// path under the anchor is legitimate: absolute entry trees and
/// dependency directories).
fn path_escapes_root(p: &str) -> bool {
    !std::path::Path::new(p).is_absolute() && p.split('/').any(|c| c == "..")
}

/// Anchor for single-file flows (`run`/`lint`/`coverage` on an
/// explicit path): the named file's own directory when the path is
/// absolute, else the working directory. Reads of that file's
/// imports then stay contained in the tree the user named, instead
/// of being judged against an unrelated cwd.
pub(crate) fn file_anchor(cwd: &Path, path: &str) -> std::path::PathBuf {
    let p = std::path::Path::new(path);
    if p.is_absolute() {
        p.parent()
            .map(std::path::Path::to_path_buf)
            .unwrap_or_else(|| cwd.to_path_buf())
    } else {
        cwd.to_path_buf()
    }
}

/// Read one resolved import path: embedded `gzv.std` sources first
/// (deterministic toolchain behavior from any directory, including
/// inside built binaries), then disk anchored at `root` (lets stdlib
/// developers iterate with a local `gzv.std/` overlay directory).
///
/// `dep_dirs` are the resolved dependency directories (absolute
/// package-cache paths): files under them are trusted package
/// content and skip the containment check. Every other path must
/// stay under `root`: relative `..` escapes are rejected
/// lexically, and everything else needs a symlink-aware canonical
/// prefix check. Rejections return `None` so the loader reports
/// its normal `E0401` missing-import diagnostic.
pub(crate) fn read_source(root: &Path, p: &str, dep_dirs: &[String]) -> Option<String> {
    if let Some(src) = toto_compiler::stdlib::get(p) {
        return Some(src.to_string());
    }
    // Root containment: `p` is a loader-resolved display path.
    // Lexically reject absolute paths and `..` escapes first
    // (cheap, no I/O), then resolve symlinks on both sides when
    // the candidate exists and require the target to stay under
    // the canonical root. Dependency directories are exempt:
    // they live outside the root by design (package cache).
    let rel = std::path::Path::new(p);
    let in_dep_dir = dep_dirs
        .iter()
        .any(|d| p == d || p.starts_with(&format!("{d}/")));
    if !in_dep_dir && path_escapes_root(p) {
        return None;
    }
    let joined = root.join(rel);
    if !in_dep_dir
        && let (Ok(c_root), Ok(c_joined)) =
            (std::fs::canonicalize(root), std::fs::canonicalize(&joined))
        && !c_joined.starts_with(&c_root)
    {
        return None;
    }
    std::fs::read_to_string(&joined).ok()
}

/// Resolve declared dependencies (empty when the manifest has no
/// `[dependencies]` — exactly today's behavior). Failures are
/// already printed; the process exit is returned.
pub(crate) fn resolve_deps(root: &Path, manifest: &Manifest) -> Result<Vec<DepEntry>, ExitCode> {
    if manifest.dependencies.is_empty() {
        return Ok(Vec::new());
    }
    match ensure(root, manifest, &Cache::from_env()) {
        Ok(dirs) => Ok(dirs
            .into_iter()
            .map(|(name, dir)| DepEntry {
                name,
                dir: dir.to_string_lossy().into_owned(),
            })
            .collect()),
        Err(e) => {
            eprintln!("{e}");
            Err(ExitCode::from(3))
        }
    }
}

/// Dependency map for `toto run <file>`: the manifest found by
/// walking up from `cwd` (the same anchor reads use); empty when
/// there is no manifest or no `[dependencies]`.
pub(crate) fn run_deps(cwd: &Path) -> Result<Vec<DepEntry>, ExitCode> {
    let Some(manifest_path) = find_root(cwd) else {
        return Ok(Vec::new());
    };
    let manifest = match read_manifest(&manifest_path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{}", e.message);
            return Err(ExitCode::from(3));
        }
    };
    if manifest.dependencies.is_empty() {
        return Ok(Vec::new());
    }
    let root = manifest_path
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."));
    resolve_deps(&root, &manifest)
}

/// Load + check the project entry; on failure the diagnostics are
/// already printed and the process exit is returned.
fn load_project(
    root: &Path,
    manifest: &Manifest,
) -> Result<
    (
        toto_compiler::project::Project,
        toto_compiler::hir::CheckedProgram,
        Vec<DepEntry>,
    ),
    ExitCode,
> {
    let entry_path = root.join(&manifest.entry);
    let entry_display = manifest.entry.clone();
    let src = std::fs::read_to_string(&entry_path).map_err(|e| {
        eprintln!("toto: couldn't read `{}`: {e}", entry_path.display());
        ExitCode::from(3)
    })?;
    let dep_entries = resolve_deps(root, manifest)?;
    // Reads anchor at the project root so `toto build` works from any
    // working directory; displays stay root-relative and stable.
    let dirs = dep_dirs(&dep_entries);
    match toto_compiler::project::load_and_check(
        &entry_display,
        &src,
        &|p| read_source(root, p, &dirs),
        &dep_entries,
    ) {
        Ok((project, checked)) => Ok((project, checked, dep_entries)),
        Err(failed) => {
            for fd in &failed.errors {
                let f = &failed.files[fd.file];
                eprint!(
                    "{}",
                    toto_compiler::render_errors(&fd.diags, &f.src, &f.path)
                );
            }
            Err(ExitCode::from(2))
        }
    }
}

/// Minimal `r#"..."#` string literal that cannot collide with `s`.
fn raw_str(s: &str) -> String {
    let mut n = 0usize;
    loop {
        let close = format!("\"{}", "#".repeat(n));
        if !s.contains(&close) {
            break;
        }
        n += 1;
    }
    format!("r{0}\"{1}\"{0}", "#".repeat(n), s)
}

/// Directory holding the workspace sources `toto build` links against
/// (baked in at compile time: build needs the source tree present).
fn workspace_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..")
}

/// Build the project executable via the generated shim crate,
/// skipping the rebuild when the fingerprint key is unchanged.
pub fn build(release: bool, offline: bool) -> ExitCode {
    let (root, manifest) = match project_root() {
        Ok(ok) => ok,
        Err(code) => return code,
    };
    let (project, checked, dep_entries) = match load_project(&root, &manifest) {
        Ok(ok) => ok,
        Err(code) => return code,
    };
    // Fingerprinted rebuilds (Phase 7, Stage 3 caching rule): the
    // key covers every input byte codegen and linking consume
    // (sources incl. dependency files, manifest, lockfile, opt
    // level, toto version). Identical key + present binary ⇒ the
    // output would be identical ⇒ skip. Any change ⇒ rebuild.
    let fingerprint = build_fingerprint(&root, release, &project);
    let finger_path = root.join("target").join(".toto-fingerprint");
    let out_path = root.join("target").join(&manifest.name);
    if out_path.is_file()
        && std::fs::read_to_string(&finger_path).ok().as_deref() == Some(&fingerprint)
    {
        println!("toto: {} is fresh, skipping rebuild", manifest.name);
        return ExitCode::from(0);
    }
    // Foreign calls lower to `toto_foreign` (Phase 5, Stage 5):
    // non-callback FFI builds and runs from generated code;
    // callback-taking externs still refuse at compile time with the
    // `toto run` / `toto test` workaround.
    let mir = toto_compiler::mir::lower(&checked);
    let opt = if release {
        toto_jit::compile::OptLevel::Speed
    } else {
        toto_jit::compile::OptLevel::Off
    };
    let artifact = match toto_jit::aot::compile_to_object(&mir, opt, &manifest.name) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("toto: codegen failed: {e}");
            return ExitCode::from(3);
        }
    };
    let build_dir = root.join("target").join("toto-build");
    let shim_dir = build_dir.join("shim");
    if let Err(e) = std::fs::create_dir_all(shim_dir.join("src")) {
        eprintln!("toto: couldn't create build dir: {e}");
        return ExitCode::from(3);
    }
    if let Err(e) = std::fs::write(
        build_dir.join(format!("{}.o", manifest.name)),
        &artifact.object,
    ) {
        eprintln!("toto: couldn't write object file: {e}");
        return ExitCode::from(3);
    }
    let ws = workspace_dir();
    let shim_manifest = format!(
        "[package]\nname = \"toto-app-shim\"\nversion = \"0.0.0\"\nedition = \"2021\"\n\n[workspace]\n\n[dependencies]\ntoto-jit = {{ path = \"{}/crates/toto-jit\" }}\ntoto-compiler = {{ path = \"{}/crates/toto-compiler\" }}\ntoto-runtime = {{ path = \"{}/crates/toto-runtime\" }}\n",
        ws.display(),
        ws.display(),
        ws.display()
    );
    if let Err(e) = std::fs::write(shim_dir.join("Cargo.toml"), shim_manifest) {
        eprintln!("toto: couldn't write shim manifest: {e}");
        return ExitCode::from(3);
    }
    let main_rs = gen_shim_main(&project, &dep_entries, &artifact);
    if let Err(e) = std::fs::write(shim_dir.join("src").join("main.rs"), main_rs) {
        eprintln!("toto: couldn't write shim sources: {e}");
        return ExitCode::from(3);
    }
    // Pin dependency resolution to the workspace lockfile so production
    // builds link exactly the dependency versions the repo was tested
    // with (two builds at different times otherwise resolve different
    // registry versions). The shim is an isolated workspace, so cargo
    // adapts the copied lock (adds the shim root) without refetching
    // when the versions are satisfiable from the local cache.
    let ws_lock = workspace_dir().join("Cargo.lock");
    if let Ok(bytes) = std::fs::read(&ws_lock) {
        let _ = std::fs::write(shim_dir.join("Cargo.lock"), bytes);
    }
    let obj_abs = build_dir.join(format!("{}.o", manifest.name));
    let mut cmd = std::process::Command::new("cargo");
    cmd.arg("build").current_dir(&shim_dir);
    if release {
        cmd.arg("--release");
    }
    if offline {
        cmd.arg("--offline");
    }
    // The object links in through a rustc link arg (absolute path):
    // the shim crate itself stays backend-agnostic. Any user RUSTFLAGS
    // are preserved in front.
    let mut rustflags = std::env::var("RUSTFLAGS").unwrap_or_default();
    if !rustflags.is_empty() {
        rustflags.push(' ');
    }
    rustflags.push_str(&format!("-C link-arg={}", obj_abs.display()));
    // Relocatable dist support (Wave 4 Stage 5): bake both dist
    // layouts as rpaths (`target/<name>` beside `target/lib`, and
    // `dist/<name>/bin` beside `dist/<name>/lib`). Missing dirs are
    // ignored by the loader, so plain `toto build` output behaves
    // exactly as before (system search); `toto dist` fills the
    // closure in and the binary runs with an empty environment.
    rustflags.push_str(" -C link-arg=-Wl,-rpath,$ORIGIN/lib:$ORIGIN/../lib");
    // Classic RPATH, not RUNPATH: the closure's transitive deps
    // (libpq → libgssapi, ...) resolve through the main binary's
    // entry, which RUNPATH does not provide (RUNPATH never
    // propagates to transitive loads).
    rustflags.push_str(" -C link-arg=-Wl,--disable-new-dtags");
    cmd.env("RUSTFLAGS", rustflags);
    eprintln!(
        "toto: linking {} ({}) ...",
        manifest.name,
        if release { "release" } else { "debug" }
    );
    match cmd.status() {
        Ok(status) if status.success() => {}
        Ok(status) => {
            eprintln!("toto: link failed (cargo exited {status})");
            return ExitCode::from(3);
        }
        Err(e) => {
            eprintln!("toto: couldn't run cargo: {e}");
            return ExitCode::from(3);
        }
    }
    let profile = if release { "release" } else { "debug" };
    // The inner link honors the standard CARGO_TARGET_DIR knob
    // (suites point it at a shared warm cache; production builds
    // default to the shim dir) — the same rule cargo applies, so
    // the binary is found wherever cargo put it.
    let link_target = std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| shim_dir.join("target"));
    let built = link_target.join(profile).join("toto-app-shim");
    let out_path = root.join("target").join(&manifest.name);
    if let Err(e) = std::fs::copy(&built, &out_path) {
        eprintln!("toto: couldn't install binary: {e}");
        return ExitCode::from(3);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&out_path, std::fs::Permissions::from_mode(0o755));
    }
    // Record the fingerprint only after a successful install: a
    // failed or interrupted build must never look fresh.
    if let Some(parent) = finger_path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Err(e) = std::fs::write(&finger_path, &fingerprint) {
        eprintln!("toto: couldn't write fingerprint: {e}");
        return ExitCode::from(3);
    }
    println!("toto: built {}", out_path.display());
    ExitCode::from(0)
}

/// `toto dist [--release] [--offline]`: build, then lay out a
/// self-contained distribution beside it (`target/dist/<name>/`
/// with `bin/<name>` + `lib/*.so.*`). The binary's baked rpath
/// (`$ORIGIN/lib:$ORIGIN/../lib`, see `build`) resolves the
/// bundled closure, so the dist runs with an empty environment
/// on any same-arch glibc host. Only the platform C runtime
/// stays system (libc, libm, libpthread, libdl, librt, libresolv,
/// NSS, ld-linux — glibc `-static` is rejected: it breaks DNS).
/// Fully-static musl is a separate toolchain proposal.
pub fn dist(release: bool, offline: bool) -> ExitCode {
    let code = build(release, offline);
    if code != ExitCode::from(0) {
        return code;
    }
    let (root, manifest) = match project_root() {
        Ok(ok) => ok,
        Err(code) => return code,
    };
    let bin = root.join("target").join(&manifest.name);
    if !bin.is_file() {
        eprintln!("toto: dist: missing binary {}", bin.display());
        return ExitCode::from(3);
    }
    let dist = root.join("target").join("dist").join(&manifest.name);
    let bindir = dist.join("bin");
    let libdir = dist.join("lib");
    for d in [&bindir, &libdir] {
        if let Err(e) = std::fs::create_dir_all(d) {
            eprintln!("toto: dist: couldn't create {}: {e}", d.display());
            return ExitCode::from(3);
        }
    }
    // Shared-lib closure via `ldd` (C locale: stable `=>` shape).
    // Bundle-by-default except the platform C runtime allowlist.
    let ldd = std::process::Command::new("ldd")
        .arg(&bin)
        .env("LC_ALL", "C")
        .output();
    let ldd = match ldd {
        Ok(o) if o.status.success() => o,
        _ => {
            eprintln!("toto: dist: `ldd` failed on {}", bin.display());
            return ExitCode::from(3);
        }
    };
    let text = String::from_utf8_lossy(&ldd.stdout);
    let mut bundled: Vec<String> = Vec::new();
    for line in text.lines() {
        let path = if let Some(i) = line.find("=>") {
            line[i + 2..].split_whitespace().next().unwrap_or("")
        } else {
            line.split_whitespace().next().unwrap_or("")
        };
        if path.is_empty() || path == "not" || !path.starts_with('/') {
            continue; // vdso, `not found` (loud below), or noise
        }
        let base = path.rsplit('/').next().unwrap_or(path);
        if is_system_lib(base) {
            continue;
        }
        let dst = libdir.join(base);
        if dst.is_file() {
            continue; // same SONAME twice (dedup)
        }
        if let Err(e) = std::fs::copy(path, &dst) {
            eprintln!("toto: dist: couldn't bundle {path}: {e}");
            return ExitCode::from(3);
        }
        bundled.push(base.to_string());
    }
    if text.contains("not found") {
        eprintln!("toto: dist: `ldd` reports missing libraries");
        return ExitCode::from(3);
    }
    let out_bin = bindir.join(&manifest.name);
    if let Err(e) = std::fs::copy(&bin, &out_bin) {
        eprintln!("toto: dist: couldn't install binary: {e}");
        return ExitCode::from(3);
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&out_bin, std::fs::Permissions::from_mode(0o755));
    }
    bundled.sort();
    println!(
        "toto: dist {} (bin + {} bundled libs)",
        dist.display(),
        bundled.len()
    );
    for b in &bundled {
        println!("toto: dist lib: {b}");
    }
    ExitCode::from(0)
}

/// Platform C runtime: stays system in a dist (glibc coherence —
/// NSS, DNS, ld-linux — never bundled, never static).
fn is_system_lib(base: &str) -> bool {
    const SYSTEM: &[&str] = &[
        "libc.so.6",
        "libm.so.6",
        "libpthread.so.0",
        "libdl.so.2",
        "librt.so.1",
        "libutil.so.1",
        "libresolv.so.2",
    ];
    if SYSTEM.contains(&base) {
        return true;
    }
    base.starts_with("ld-linux") || base.starts_with("libnss_") || base == "linux-vdso.so.1"
}

/// Fingerprint key: every input byte codegen and linking consume.
/// Sources (entry + imports + dependency files, in loader order),
/// manifest text, lockfile text when present, opt level, and the
/// toto version. FNV-1a/64, hex (local-dev staleness check only,
/// not crypto: publish integrity comes from the release-pipeline
/// SHA-256 + Sigstore attestation, and the check-then-build race
/// is accepted for local builds).
fn build_fingerprint(
    root: &Path,
    release: bool,
    project: &toto_compiler::project::Project,
) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    let mut mix = |bytes: &[u8]| {
        for b in bytes {
            h ^= *b as u64;
            h = h.wrapping_mul(0x100000001b3);
        }
        h ^= 0xff;
        h = h.wrapping_mul(0x100000001b3);
    };
    for f in &project.files {
        mix(f.path.as_bytes());
        mix(f.src.as_bytes());
    }
    if let Ok(t) = std::fs::read(root.join("toto.toml")) {
        mix(&t);
    }
    if let Ok(t) = std::fs::read(root.join("toto.lock")) {
        mix(&t);
    }
    mix(if release { b"speed" } else { b"none" });
    mix(env!("CARGO_PKG_VERSION").as_bytes());
    // Link-recipe version (Wave 4 Stage 5): the fingerprint must
    // change whenever the link args do, or stale pre-recipe
    // binaries skip the rebuild and ship without the rpath.
    // Bump this when the RUSTFLAGS link-arg recipe changes.
    mix(b"link-recipe-rpath-v1");
    format!("{h:016x}")
}

/// Rust-safe alias for a closure-body link symbol (see above).
fn body_alias(id: u32) -> String {
    format!("toto_body{id}")
}

/// Generate the shim crate's `main.rs`: embedded sources, link-symbol
/// tables from the build, and the `run_aot` hosting call.
fn gen_shim_main(
    project: &toto_compiler::project::Project,
    dep_entries: &[DepEntry],
    artifact: &toto_jit::aot::AotArtifact,
) -> String {
    let mut src = String::new();
    src.push_str("// Generated by `toto build`; do not edit.\n");
    src.push_str("use std::collections::HashMap;\nuse std::io::Write;\n\n");
    src.push_str("static SOURCES: &[(&str, &str)] = &[\n");
    for f in &project.files {
        src.push_str(&format!(
            "    ({}, {}),\n",
            raw_str(&f.path),
            raw_str(&f.src)
        ));
    }
    src.push_str("];\n");
    // Dependency map: name → package directory display string. The
    // strings are table keys only (never touched on disk at
    // runtime), baked at build time so startup resolution is
    // byte-identical to build-time resolution on any cwd.
    src.push_str("static DEPS: &[(&str, &str)] = &[\n");
    for d in dep_entries {
        src.push_str(&format!(
            "    ({}, {}),\n",
            raw_str(&d.name),
            raw_str(&d.dir)
        ));
    }
    src.push_str("];\n");
    src.push_str(&format!(
        "static ENTRY: &str = {};\n\n",
        raw_str(&project.files[project.entry].path)
    ));
    // `JitTaskCtx` crosses the shim boundary only as an opaque pointer
    // (created and consumed inside `toto-jit`); it is never read or
    // written here, so the layout warning does not apply.
    src.push_str("#[allow(improper_ctypes)]\nextern \"C\" {\n");
    for (_, sym) in &artifact.fn_symbols {
        src.push_str(&format!(
            "    fn {sym}(ctx: *mut toto_jit::task::JitTaskCtx) -> u64;\n"
        ));
    }
    // Body symbols carry a `$` suffix by design (see `body_fn_name`:
    // Toto identifiers cannot spell it, so user functions can never
    // collide with closure bodies). Rust identifiers cannot spell `$`
    // either, so bodies are declared under a safe alias pinned to the
    // real link symbol with `#[link_name]`.
    for (id, sym) in &artifact.body_symbols {
        src.push_str(&format!(
            "    #[link_name = \"{sym}\"]\n    fn {}(ctx: *mut toto_jit::task::JitTaskCtx) -> u64;\n",
            body_alias(*id),
        ));
    }
    src.push_str("}\n\n");
    src.push_str("fn main() {\n    std::process::exit(run());\n}\n\nfn run() -> i32 {\n");
    src.push_str("    let mut workers = 1usize;\n");
    src.push_str("    let mut args = std::env::args().skip(1);\n");
    src.push_str("    while let Some(a) = args.next() {\n");
    src.push_str("        if a == \"--workers\" {\n");
    src.push_str("            match args.next().and_then(|n| n.parse::<usize>().ok()) {\n");
    src.push_str("                Some(n) if n >= 1 => workers = n,\n");
    src.push_str("                _ => { eprintln!(\"toto: `--workers` needs a positive number\"); return 3; }\n");
    src.push_str("            }\n");
    src.push_str("        } else { eprintln!(\"toto: unexpected argument `{a}`\"); return 3; }\n");
    src.push_str("    }\n");
    src.push_str("    let entry_src = SOURCES.iter().find(|(p, _)| *p == ENTRY).map(|(_, s)| *s).unwrap_or(\"\");\n");
    src.push_str("    let table: HashMap<&str, &str> = SOURCES.iter().copied().collect();\n");
    src.push_str("    let deps: Vec<toto_compiler::project::DepEntry> = DEPS.iter().map(|(n, d)| toto_compiler::project::DepEntry { name: n.to_string(), dir: d.to_string() }).collect();\n");
    src.push_str("    let (project, checked) = match toto_compiler::project::load_and_check(ENTRY, entry_src, &|p| table.get(p).map(|s| s.to_string()), &deps) {\n");
    src.push_str("        Ok(ok) => ok,\n");
    src.push_str("        Err(failed) => {\n");
    src.push_str("            for fd in &failed.errors {\n");
    src.push_str("                let f = &failed.files[fd.file];\n");
    src.push_str("                eprint!(\"{}\", toto_compiler::render_errors(&fd.diags, &f.src, &f.path));\n");
    src.push_str("            }\n");
    src.push_str("            return 2;\n");
    src.push_str("        }\n");
    src.push_str("    };\n");
    src.push_str("    let mut entries = HashMap::new();\n");
    for (name, sym) in &artifact.fn_symbols {
        src.push_str(&format!(
            "    entries.insert({name:?}.to_string(), {sym} as *const () as usize);\n"
        ));
    }
    src.push_str(if artifact.body_symbols.is_empty() {
        "    let bodies = HashMap::new();\n"
    } else {
        "    let mut bodies = HashMap::new();\n"
    });
    for (id, _sym) in &artifact.body_symbols {
        src.push_str(&format!(
            "    bodies.insert({id}u32, {} as *const () as usize);\n",
            body_alias(*id),
        ));
    }
    src.push_str("    let chan_types: Vec<toto_compiler::hir::Ty> = vec![\n");
    for ty in &artifact.chan_types {
        src.push_str(&format!(
            "        {},\n",
            toto_jit::aot::ty_to_rust_expr(ty)
        ));
    }
    src.push_str("    ];\n");
    let entry_sym = artifact
        .fn_symbols
        .iter()
        .find(|(n, _)| n == "main")
        .map(|(_, s)| s.clone())
        .unwrap_or_else(|| "toto_fn_main".to_string());
    src.push_str(&format!(
        "    let outcome = toto_jit::task::run_aot(&project.program, &checked, toto_runtime::RuntimeConfig {{ workers, ..Default::default() }}, {entry_sym} as *const () as usize, entries, bodies, chan_types);\n"
    ));
    src.push_str("    let _ = std::io::stdout().write_all(&outcome.stdout);\n");
    src.push_str("    match outcome.result {\n");
    src.push_str("        Ok(code) => code,\n");
    src.push_str("        Err((diag, trace)) => {\n");
    src.push_str("            eprint!(\"{}\", toto_compiler::render_panic_multi(&diag, &trace, &project));\n");
    src.push_str("            1\n");
    src.push_str("        }\n");
    src.push_str("    }\n}\n");
    src
}

/// Run every `tests/*.gzv` through the `toto run` path and report.
pub fn test_all() -> ExitCode {
    let (root, manifest) = match project_root() {
        Ok(ok) => ok,
        Err(code) => return code,
    };
    let dep_entries = match resolve_deps(&root, &manifest) {
        Ok(d) => d,
        Err(code) => return code,
    };
    let tests_dir = root.join("tests");
    let mut cases: Vec<PathBuf> = Vec::new();
    if let Ok(entries) = std::fs::read_dir(&tests_dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "gzv") {
                cases.push(path);
            }
        }
    }
    cases.sort();
    if cases.is_empty() {
        println!("toto: no tests in tests/");
        return ExitCode::from(0);
    }
    let mut passed = 0usize;
    let mut failed = 0usize;
    for case in &cases {
        let name = case
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let src = match std::fs::read_to_string(case) {
            Ok(src) => src,
            Err(e) => {
                println!("FAIL {name} (couldn't read: {e})");
                failed += 1;
                continue;
            }
        };
        // Root-relative display keeps failure output stable; reads
        // anchor at the root so tests resolve like the entry does.
        let display = case
            .strip_prefix(&root)
            .unwrap_or(case.as_path())
            .to_string_lossy()
            .into_owned();
        let dirs = dep_dirs(&dep_entries);
        let loaded = toto_compiler::project::load_and_check(
            &display,
            &src,
            &|p| read_source(&root, p, &dirs),
            &dep_entries,
        );
        let (project, checked) = match loaded {
            Ok(ok) => ok,
            Err(failed_load) => {
                println!("FAIL {name} (exit 2)");
                for fd in &failed_load.errors {
                    let f = &failed_load.files[fd.file];
                    eprint!(
                        "{}",
                        toto_compiler::render_errors(&fd.diags, &f.src, &f.path)
                    );
                }
                failed += 1;
                continue;
            }
        };
        let (code, stdout, stderr_text) = run_loaded(&project, &checked, 1);
        if code == 0 {
            println!("ok {name}");
            passed += 1;
        } else {
            println!("FAIL {name} (exit {code})");
            let _ = std::io::stdout().write_all(&stdout);
            eprint!("{stderr_text}");
            failed += 1;
        }
    }
    println!("toto: {passed} passed, {failed} failed");
    if failed > 0 {
        ExitCode::from(1)
    } else {
        ExitCode::from(0)
    }
}

/// Execute a loaded project exactly like `toto run`: runtime executor
/// for concurrent programs, interpreter otherwise. Returns
/// (exit code, captured stdout, rendered stderr).
pub(crate) fn run_loaded(
    project: &toto_compiler::project::Project,
    checked: &toto_compiler::hir::CheckedProgram,
    workers: usize,
) -> (i32, Vec<u8>, String) {
    if checked.uses_concurrency {
        let outcome = toto_runtime::run_checked(
            &project.program,
            checked,
            toto_runtime::RuntimeConfig {
                workers,
                ..toto_runtime::RuntimeConfig::default()
            },
        );
        return match outcome.result {
            Ok(code) => (code, outcome.stdout, String::new()),
            Err((diag, trace)) => {
                let err = toto_compiler::render_panic_multi(&diag, &trace, project);
                (1, outcome.stdout, err)
            }
        };
    }
    match toto_compiler::run_program(&project.program, &checked.externs) {
        (Ok(code), stdout) => (code, stdout, String::new()),
        (Err((diag, trace)), stdout) => {
            let err = toto_compiler::render_panic_multi(&diag, &trace, project);
            (1, stdout, err)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lexical_escapes_are_rejected() {
        assert!(path_escapes_root("../secret.gzv"));
        assert!(path_escapes_root("sub/../../secret.gzv"));
    }

    #[test]
    fn absolute_paths_defer_to_canonical_check() {
        // Absolute paths are decided by the canonical prefix
        // check (under-anchor is legitimate), not lexically.
        assert!(!path_escapes_root("/etc/passwd"));
        assert!(!path_escapes_root("/proj/lib.gzv"));
    }

    #[test]
    fn normal_project_paths_are_kept() {
        assert!(!path_escapes_root("main.gzv"));
        assert!(!path_escapes_root("lib/shared.gzv"));
        assert!(!path_escapes_root("gzv.std/json"));
    }

    #[test]
    fn dot_segments_are_not_escapes() {
        // `./` and interior `.` stay under the root.
        assert!(!path_escapes_root("./main.gzv"));
        assert!(!path_escapes_root("lib/./shared.gzv"));
    }
}
