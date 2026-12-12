# 017P — native foreground console lease

Syscalls 88/89/90 claim, release and read the native foreground interrupt generation. Only a console stdin holder may claim; competing native claims fail with EBUSY. The shell holds a drop guard and process exit releases the lease. Ctrl+C is consumed during native foreground execution instead of being queued to stdin. Graphical Stop only targets a native lease and is muted when idle. Existing Linux foreground group is checked on claim, but Linux acquisition is not synchronized with the native lease. This is a single physical console, not independent terminal sessions or full POSIX job control. Legacy generation syscall 83 remains available. No compilation or VM testing performed.

Test: run nativepipe with a long-running stage; click Stop, check pipestatus 130, then type a new command. Verify idle Stop does not inject input. Verify a second native claim returns EBUSY and owner exit releases the lease.
