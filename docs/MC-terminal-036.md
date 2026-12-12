# MC terminal 036

Graphical terminal dimension changes now queue a coalesced SIGWINCH for the Linux foreground process group. The existing job-control worker delivers the signal in task context, independently of keyboard signals. Unchanged dimensions do not generate notifications. The worker checks that the target group is still foreground. This covers the shared graphical console, not independent PTY resizing.

Manual test: launch mc, resize the terminal repeatedly, verify panels redraw, and verify Ctrl-C remains functional. Requires compilation and guest testing.
