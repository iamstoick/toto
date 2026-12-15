# Security policy (Enterprise Wave 0 — verdict APPROVED 2026-11-19; disclosure process live; §Handling step 5 timelines are PROPOSED, not in effect until approved)

## Threat model (scope of trust)

Toto programs run with the invoking user's process privileges:
`unsafe` FFI trampolines execute native code in-process and JIT
output is not sandboxed. Do NOT run untrusted `.gzv` programs or
untrusted packages. Network surfaces (`net`, `tls`, `db`, `ldap`,
`oidc`) enforce the guards documented in their modules (loopback
defaults, plaintext refusal, chain verification); hostname
verification for non-loopback TLS and LDAPS migration are tracked
follow-ups, so treat non-loopback peers as untrusted until those
land. `net_tcp_listen_any` / `net_udp_bind_any` are the explicit
opt-in to a LAN-visible socket: a program that binds them accepts
traffic from the whole local network, so they must only serve
TLS (or pairing-gated) peers. The X11 adapter (`x11_fake_key` /
`x11_fake_button` / `x11_fake_motion`) injects input as the
invoking user — running a program with X11 access trusts it
exactly as much as running it at all, so do not run untrusted
programs on a machine where you care about input integrity.

## Where to report

Use **GitHub private vulnerability reporting** on the Toto
repository (Security tab → "Report a vulnerability"). Reports
stay private between the reporter and the maintainers; do not
open a public issue for a suspected vulnerability. If private
reporting is unavailable, contact the maintainers through the
repository's listed contact and ask for a secure channel —
do not include exploit details in a public message.

## What to include

- The version or commit under test (`toto --version` output,
  or the commit hash).
- The platform (OS, architecture) and how Toto was built
  (release binary, `cargo build`, `toto build` output).
- Steps to reproduce, with the smallest program that shows
  the issue (`.gzv` source preferred over prose).
- Impact as you see it: what an attacker gains (code
  execution, information disclosure, denial of service, trust
  boundary crossed) and who is affected (authors of Toto
  programs, operators running them, end users of built
  binaries).
- Your contact and whether you want credit, plus any
  embargo needs on your side.

## Handling process

1. **Acknowledge** receipt (PROPOSED: within 2 business days —
   flagged for approval at acceptance review).
2. **Triage**: confirm, severity, affected versions. The
   reporter gets the severity assessment and the planned
   course (patch, mitigation, or wont-fix with rationale).
3. **Fix** on a private branch; regression test added to the
   suite (the fix ships with its proof, per project
   discipline).
4. **Coordinated disclosure**: release the patch, publish an
   advisory, then disclose publicly. The reporter is credited
   unless they decline.
5. Timeline proposals (flagged, not committed): acknowledgement
   2 business days; severity assessment 5 business days;
   patch for critical issues 30 days. These numbers take
   effect only on user approval — until then they are the
   proposal under review.

## Scope

Toto-the-toolchain (compiler, runtime, JIT, CLI, stdlib,
build/packaging) and the release artifacts (binaries, SBOMs,
attestations). Reports about example programs in `apps/` are
welcome but triaged as samples, not product. Out of scope:
third-party crates in the dependency tree (report upstream;
we upgrade and backport), the reporter's own Toto programs.

## No bounty program

There is no paid bounty. Credit in the advisory and our
thanks are what is offered.
