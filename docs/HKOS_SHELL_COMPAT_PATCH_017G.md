# 017G — foreground native pipeline interruption

Based on 017F Fixed. Ctrl+C increments a console-wide generation counter; syscall 83 exposes it to processes with a readable console at descriptor zero. The shell snapshots it before spawning and polls it while waiting. A change sends SIGINT to pending direct children, escalates to kill after 500 ms and bounds cleanup to five seconds. Interrupted pipelines return 130; timeouts still return 124. The desktop Stop toolbar button injects Ctrl+C through the existing console input path.

## Guest checks (not executed)
- Run `pipetimeout 0`, then `nativepipe pipeproduce 16777216 | pipeverify 16777216`; press Ctrl+C while running, or click Stop. Check `pipestatus` for 130 if interruption occurred before completion. Repeat with a deliberately long-running native executable if transfer finishes too quickly.
- Check `nativepipestatus` and `ps` for remaining children; verify shell accepts another command.
- Run an ordinary pipeline without interruption and check exit status 0.
- Restore `pipetimeout 30000`.

## Limitations
Single shared console; not POSIX process groups or descendant termination. Ctrl+C retains existing console byte delivery and may remain queued. Stop also acts like Ctrl+C at idle. Polling begins after spawning; cancellation cannot interrupt a blocked spawn. No compilation or guest execution in this environment. Syscall 83 must be reconciled with independent changes. Rebuild kernel and userspace together.
