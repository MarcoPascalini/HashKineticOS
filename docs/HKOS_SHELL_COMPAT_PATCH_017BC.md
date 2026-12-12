# 017BC — stop/resume churn regression

Run `groupchurntest` in Kinetic Terminal. Three native tasks, 64 immediate stop/resume pairs, final parked snapshot, resume, kill and reap. Bounded polling and existing Group cleanup. Run with 1 and 4 CPUs. This is a sampled regression, not an atomic barrier or proof of simultaneous callers. No compilation or VM execution performed.
