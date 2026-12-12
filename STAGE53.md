# Stage 53 — module lookup and execveat correctness

Windows: qualified module names no longer resolve to built-in modules merely because their basename matches. Qualified loaded DLL lookup uses ASCII case-insensitive comparison and retains ambiguity rejection. FreeLibrary distinguishes unknown handles from known external DLLs whose unloading is not implemented.

Linux: execveat validates flags, honors final-component AT_SYMLINK_NOFOLLOW with ELOOP, and explicitly reports ENOSYS for empty-path descriptor execution. Nonempty paths with AT_EMPTY_PATH are accepted. Path-based resolution still has a lookup-to-execution race; this is not a security certification.

Acceptance: test qualified nonexistent kernel32.dll lookup, qualified mixed-case loaded DLL lookup, invalid FreeLibrary handles, execveat unknown flags, final symlink with NOFOLLOW, and ordinary dynamic executable launches. Run existing mixrun basic, threaded and dynamic fixtures in both launch orders on 1 and 4 CPUs. No Rust compiler or guest execution available here. DLL initialization and unloading remain incomplete. Source-only archive; compile fixtures locally.
