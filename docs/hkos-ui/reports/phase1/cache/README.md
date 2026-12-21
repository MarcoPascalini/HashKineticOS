# Offline cache recovery

From the repository root, use one or more flat folders holding Debian Bookworm InRelease, Packages.gz and .deb files.

    cargo run --locked --offline --manifest-path tools/hk-tests/Cargo.toml --bin hk-media -- --cache D:/cache1 --cache D:/cache2 build/media ncurses-base java-common

Existing destination files must validate. Missing files are imported in cache order after verification. A damaged cache entry is skipped. Use --download after the double dash to allow HTTPS for missing files. Keep the release and index from the same snapshot. Copy the verified files to a mounted volume. In HKOS adjust the path and run

    hk offline /mnt/disk0p1 ncurses-base java-common -y
    hk list
    hk check

The host skipped a corrupt ncurses-base and imported a valid copy from the next folder. QEMU with no network adapter booted the previous guest build with the newly assembled media. Windows 7-Zip created and tested an archive, Linux BusyBox ran, and hk installed both packages in live RAM. This run does not test persistence or execution of Java. Public mirror and Nano limitations in the media report remain open. No Debian archives included.
