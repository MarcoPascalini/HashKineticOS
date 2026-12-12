<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# pure/
- Network settings are validated by netcfg.rs, saved root-owned in /home/.hkos/network.conf and applied live by net::apply_settings; NET_SETTINGS_SET is root-only so the owner edits them in the My Network window.
- Native updates go through update.rs (Ed25519 over exact manifest bytes, anti-downgrade vs highest confirmed, A/B trial boots with auto-rollback) so loader and UI share one tested policy.
- Debian/Ubuntu package metadata (version order, Packages stanzas, Depends) is parsed only by debpkg.rs so the `hk` tool and the D1 runtime share one host-tested rule set that refuses malformed input.
- hk unpacks only entries accepted by hkdb::check_entry (no absolute/.. paths, no setuid, symlinks stay in root, never /home/.hkos or hk state) and refuses files owned by another package.
- Linux personality: ELF classification, load bias, initial stack and Linux record layouts live only in linux_abi.rs; kernel/src/linux.rs maps/moves bytes, keeps W^X, loads fixed-address binaries in place above the 64 KiB NULL guard and reports unknown syscalls once as HKOS_LINUX_UNSUPPORTED.
- Start menu entries for installed Linux software come only from desktop_entry.rs (.desktop parse/filter, traversal-free icon paths) and png.rs (bounded decode); entries whose program file is missing are hidden so the menu never shows dead apps.
- Task Manager figures and End task permission come only from taskmgr.rs (tick-delta CPU share, owner-or-root, never pid 0/1) so the UI cannot end other accounts' or system tasks.
