# Patch 017E — native pipeline regression tools

Rebuild userspace, kernel and boot image. In Kinetic Terminal run:

- `nativepipe pipeproduce 0 | pipeverify 0`
- `nativepipe pipeproduce 1048576 | pipeverify 1048576`
- `nativepipestatus` (expect two zero statuses)
- `pipefail on`
- `nativepipe pipeproduce invalid | pipeverify 0` (expect stage statuses 2 and 0, overall 2)
- `pipestatus`
- `pipefail off`

The producer emits deterministic binary data; verifier checks every byte and EOF. Tests are manual and may hang if kernel pipe scheduling or endpoint lifetime is defective. No timeout or cancellation is implemented. Use a disposable VM. Status collection applies only to native pipelines and completed waits; failed startup clears the vector. Wait errors use 125. No compilation or guest execution performed.
