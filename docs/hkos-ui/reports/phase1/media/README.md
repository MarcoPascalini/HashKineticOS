# Phase 1 signed package media and networking

QEMU guest build d98ed3902dd4a96f18bcdc00e7a5d4b3. The serial logs here are filtered excerpts. The JPEGs show guest screens.

* Windows 7-Zip 26.06 created verify.7z from welcome.txt and tested its integrity. Linux BusyBox then listed /home/user/Applications and exited successfully.
* With an unresponsive primary DNS server the secondary resolved mirror.test. Guest wget downloaded Debian Bookworm InRelease, Packages.gz and ncurses-base from a local HTTP server. The guest verified the signed index, installed ncurses-base, listed 56 files and read /etc/terminfo/README.
* The incomplete Nano set was refused. Only ncurses-base remained listed. Host validation also rejected a damaged archive and accepted java-common and ncurses-base. Host tests passed 109, ignored 1.
* Public hk update timed out on DNS after three attempts. Host HTTPS retrieval failed with SEC_E_NO_CREDENTIALS. Five of six Nano archives verified. See p3nano.log for the missing package URL. Nano launch, public downloads, HTTP status retries and successful IPv6 fallback remain unverified.

## Prepare media from the project root

Use a flat directory with matching Bookworm InRelease, amd64 Packages.gz and package archives. Run the following to verify or fetch missing files on a networked host. Omit --download for local verification only.

    cargo run --locked --manifest-path tools/hk-tests/Cargo.toml --bin hk-media -- --download build/p3media nano

After verification succeeds copy the directory contents to a mounted volume and adjust the guest path as needed.

    hk offline /mnt/disk0p1 nano
    hk list

The patch contains source and evidence. Debian packages and disk images are excluded.
