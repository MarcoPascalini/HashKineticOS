# 017AY — optimistic personality eligibility revalidation

The process-group snapshot samples native eligibility before and after scheduler counting. Observed changes return EAGAIN through the existing ABI. No personality lock is held across scheduler counting. The desktop labels complete sampled parking as Parked (sample), not a certified barrier.

Limitations: ABA transitions and changes after the second sample remain possible. This is not an atomic SMP barrier. No compilation or runtime validation was performed. Run threadstoptest, stoptest, grouptest, jobtest and shellselftest on a multicore build; exercise concurrent personality transitions and Hold/Resume. Automated concurrency and authorization tests remain outstanding.
