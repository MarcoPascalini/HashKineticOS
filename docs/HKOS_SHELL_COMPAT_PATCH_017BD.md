# 017BD — native job regression suite

Run `jobsuite` in Kinetic Terminal, then `pipestatus`. Nine existing regressions run sequentially, fail fast, and report elapsed time and aggregate status. Run `consoletest` separately. No atomic SMP barrier or personality publication regression is added. Static checks only; compilation and runtime not verified.
