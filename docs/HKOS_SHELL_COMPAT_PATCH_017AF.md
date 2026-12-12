# 017AF — multithreaded suspension regression

Run `threadstoptest` in Kinetic Terminal. Creates two worker threads plus the main task, checks three live tasks, two stop/resume generations and normal completion. Bounded polling; group RAII cleanup on failure. Timing-sensitive under slow emulation. No new ABI. Does not establish an atomic SMP barrier or prove user-mode progress between requests. Compilation and VM execution pending.
