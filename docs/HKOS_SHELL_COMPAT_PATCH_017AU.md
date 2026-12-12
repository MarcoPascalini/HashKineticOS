# 017AU — admission-consistent suspension snapshots

Process publication and thread admission advance a group-local sequence under the existing admission lock. Suspension snapshots reject changes to this sequence, stop epoch, stop owner or closed state with EAGAIN. Task Manager displays Refreshing instead of an unknown state on failed snapshots. This is optimistic snapshot validation, not a persistent SMP suspension barrier. Personality transitions and scheduler wakeups are not serialized by this sequence. No ABI changes.

Manual regression: run threadstoptest on four virtual CPUs; repeat Hold/Resume in Jobs while creating descendants; verify transient snapshots do not report stale counts. Terminate during Hold and verify no stale parked status persists. These tests require a booted HKOS and were not run here.
