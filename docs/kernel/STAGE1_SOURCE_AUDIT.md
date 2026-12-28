# Stage 1 source audit

ReactOS checkout 5b02d3862ac29805647b732967d457c50d62fff1. Run python scripts/reactos-inventory.py from the project root. The CSV inventory has one row per lexical candidate. It includes upstream tests, applications, libraries, drivers, repeated exports, internal helpers and third-party components. It is not a list of mandatory kernel APIs.

The scan found 192,982 occurrences across 15,242 scanned files. Of 128,455 distinct names, 2,395 have at least one normalized name candidate and 126,060 have no match. The ntoskrnl subtree has 167 matching and 6,560 unmatched occurrences. A match ignores underscores and case, lists up to twelve Rust locations and does not check ABI, signatures or semantics. Names can collide. Macro-generated entries, nested declarators, assembly, conditional builds and renamed implementations require manual reconciliation. The scan covers kernel/src, user/src and bios/src Rust functions and quoted dispatch arms. It cannot establish a completion percentage.

Review.csv flags 106 placeholder markers, 270 constant returns and 321 other success paths. Some are legitimate, including tests and defaults. Unmarked false successes may be absent. Line numbers apply to this snapshot.

## Findings

- Removed three shadowed NT memory lock branches, an unrelated RTL Unicode handler from OpenGL dispatch and duplicate CRT fallbacks for clearerr and ferror.
- NT memory lock and unlock now reject unsupported pinning without rewriting caller addresses. Selected process and object information setters no longer acknowledge unapplied changes. These are unsupported paths, not completed services.
- Review CLR floating point handling in kernel/src/clr_pe.rs and Linux locking in kernel/src/linux.rs. Next verify actual effects of locking, protection and file-backed mappings under concurrency. No new runtime or graphics support is claimed.
