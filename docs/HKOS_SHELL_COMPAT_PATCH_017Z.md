# 017Z — job diagnostics
Adds jobinfo %GROUP, showing tracked stage PIDs, collected exit codes, requested suspension and kernel active membership via existing syscall 87. The count is a snapshot, not a suspension acknowledgement. Help, completion and terminal discovery updated. No new syscall. Interactive stdin reattachment and graphical job panel remain pending. Rust/QEMU not run.
Manual test: nativebg groupchild sleep; jobs; jobinfo %GROUP; hold %GROUP; jobinfo %GROUP; bg %GROUP; jobwait %GROUP.
