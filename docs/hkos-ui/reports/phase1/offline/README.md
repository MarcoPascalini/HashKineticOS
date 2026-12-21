# HKOS Phase 1 follow-up

Build df47c97cf965ca91e1631313090c3fad. Extract the cumulative patch over the project root and rebuild. This is source and evidence, without an ISO or Debian archives.

## Offline installation

Place the signed Debian Bookworm InRelease, its main/binary-amd64/Packages.gz, and matching .deb files together in one directory. Keep original archive filenames. Include dependencies in the same directory. Use a current signed release from a trusted source. Media freshness and rollback protection beyond the existing signature verifier have not been established.

For media mounted at /mnt/disk0p1, run as administrator

    hk offline /mnt/disk0p1 ncurses-base libx11-data
    hk list
    hk check

Review the package plan before confirming. The offline resolver only sees the supplied files and installed versions. It uses Debian signatures, the signed index digest and each archive digest. Missing dependencies stop the plan. The online index stays separate. The package manager skips maintainer scripts. Live RAM sessions lose changes on restart.

## Results and limitations

- The original guest installed both packages but lost them on reboot (p1media and p1recheck). A separate guest rejected a one-byte modification in ncurses-base (p1reject).
- The corrected build installed both packages on a blank 128 MiB disposable HKFS2 disk. After reboot without the media, HKOS restored 251 files. hk check checks existence. Reading /etc/terminfo/README verified actual contents for that file. Removing libx11-data removed 195 files. A second cold boot restored only the 56 ncurses-base files. See p1resource, p1verifyboot and p1last for selected serial output.
- Windows 7-Zip x64 information output and Linux BusyBox directory listing exited successfully. These were staged programs, separate from the offline installation test.
- The snapshot covers standalone resource packages in selected documentation, X11, terminal and related data directories. It stores data and ownership together with a 32 MiB total limit. Restored regular files have no execute bits. Symlinks may only name local siblings. Executable packages, dependent packages, services, and other system paths are session-only. This is not a general application persistence solution. Large snapshots, power loss during publication and upgrades need further testing.
- Explorer right-click on welcome.txt and drag to desktop were tested at 1280 by 800. The terminal read back Desktop/welcome.txt. Other resolutions and scrolled lists still need coverage.
- The e1000 guest received DHCP. QEMU packet capture showed two outgoing UDP queries to 10.0.2.3 port 53 and no returning DNS response. The cause beyond the guest boundary is unresolved. Debian online update, download and Midnight Commander installation remain blocked. Physical devices were not tested.

Logs in this directory are selected guest lines and full host test logs. Earlier build receipts and evidence remain in the parent directory.
