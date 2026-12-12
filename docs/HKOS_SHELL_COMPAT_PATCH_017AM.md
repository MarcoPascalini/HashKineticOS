# 017AM — Task Manager native job state

Task Manager labels show job ID, Active/Holding/Parked state, and parked/eligible task counts from the existing scheduler snapshot. Active means no stop request, not necessarily executing. Parked is a point-in-time checkpoint count, not an SMP barrier. Failed snapshots show ?. Labels are gated by session UID authorization against the displayed process. Existing per-process End task behavior is unchanged. No new ABI. Group actions and aggregated resource rows remain pending. Build and VM tests required.
