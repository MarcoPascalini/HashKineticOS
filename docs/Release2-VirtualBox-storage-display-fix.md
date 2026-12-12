# VirtualBox storage and display patch

Raises the automatic blank scan ceiling to 2 GiB; every byte must still be successfully read as zero before any initialization. Existing foreign and damaged media remain protected. Boot may take longer. The HKOS data partition backs C:, not D:. Unknown disks above the limit still require explicit Installer provisioning. GPT publication is backup-first.

Adds VirtualBox dword VRAM reporting fallback and additional aligned modes, retaining geometry, format, aperture and mode readback checks. VMSVGA is not implemented by this patch. Desktop shows probe reason for limited mode lists.

Validation: source inspection and ZIP integrity only; Rust toolchain and VirtualBox unavailable. Test on a disposable blank 2 GiB VM disk, then reboot and verify persistence. Test nonzero tail and I/O failure refusal. Use VBoxSVGA with 128 MiB video memory and 3D disabled; verify resolution preview and rollback.
