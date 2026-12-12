<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# Add/Remove Programs

Native Start-menu window backed by the shipped `/bin/hk`, not a second installer.

## Supported scope
- Installed packages from hk's real status file; available packages from its verified cached index.
- Search, 100-entry catalog pages, visible-row selection, installed versions and dependency summaries.
- Update list over HTTPS with the existing signed InRelease/checksum validation.
- Install review: exact resolved packages/versions and download size, requested vs dependency packages.
- Remove review: required-by blockers; explicit permanent-deletion and retained-dependency/settings notice.
- Setup/removal scripts are never run. Confirmation requires acknowledging this warning.
- Review hashes bind the plan and installed status; changed state requires another review.
- One window operation at a time, off the desktop task, with bounded private output, errors and refreshed package state.
- Only administrator sessions can change packages; other sessions may browse/search.
- The window is intentionally transient, like Task Manager; reopening reads hk state, not a saved pending confirmation.

Current repository remains **Debian 12/bookworm main amd64**. This window does not add Ubuntu/Fedora
repositories or promise that installed software is compatible. Maintainer scripts, service setup,
automatic orphan dependency removal, transactional rollback and physical hardware qualification
are not supplied by this change. Cached browsing needs no network; refresh/install needs networking.

## Upstream assessment and reuse
PackageKit is the mature comparison: its daemon exposes transactions over D-Bus and delegates to
distribution package managers; the client stack uses GLib/GObject/GIO and typically PolicyKit.
Its daemon has GPL-family licensing and client library LGPL-2.1-or-later licensing; backend
maintenance is distribution-specific. These are viable Linux-user-space integrations, not an
available native HKOS service/authorization stack, and adopting it would not itself supply hk's
package semantics. No PackageKit source is copied. Sources:
[upstream](https://github.com/PackageKit/PackageKit),
[introduction](https://www.freedesktop.org/software/PackageKit/pk-intro.html),
[client dependencies/license](https://packagekit.freedesktop.org/doc/).

Reuse for this scope is the already-integrated hk engine: shared bounded Debian parsing/resolution,
RustCrypto SHA-256/OpenPGP verification, rustls HTTPS, lzma-rust2/ruzstd decompression and strict
archive checks. Their existing licenses and security boundaries are unchanged. UI code does not
parse archives, download unsigned packages, run shell commands, or run maintainer scripts.

## Verification
`tools/qemu-acceptance/programs.py` boots a fresh live administrator session, uses the actual native
window, updates Debian's signed index, searches/reviews/installs/runs/removes GNU hello, checks the
required-library blocker and cancellation/acknowledgement, and saves screenshots under
`/tmp/hk-programs`. Run after building user release, kernel debug and loader debug in their own
crate directories. Host tests live in `kernel/src/pure/programs.rs` and the existing hkdb/hkpkg tests.
Observed results are recorded in STATUS.md, not inferred from implementation.
