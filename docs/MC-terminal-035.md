# MC 035: console read semantics
Linux console reads now use VMIN/VTIME, including immediate, timed, minimum-byte and interbyte modes. TCSETSF discards queued input; FIONREAD reports queued bytes. Existing PTY paths are present but not runtime verified. No full termios, signal or nonblocking descriptor certification. Rust compiler unavailable.
