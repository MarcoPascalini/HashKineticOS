<!-- Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. -->
# drivers/
- NICs go through nic.rs (enum over e1000/virtio-net/rtl8139, polled); protocol parsing stays host-tested in pure/ (net6.rs, net::tcp::Reasm).
- DISKS indices are permanent handles: entries are never removed or reordered; unplugged disks become Disk::Removed tombstones whose I/O fails, so no stale reference can retarget another disk. usbd polls root-port change bits (events can be eaten by command waits) and calls foreign::refresh, the single idempotent partition reconciliation for boot and hotplug.
