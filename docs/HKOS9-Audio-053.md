# Patch 053
- Retry sound worker startup on subsequent events if kernel thread allocation fails.
- Audio device window provides an audible notification preview when system sounds are enabled and identifies the existing sound setting.
- PC speaker only; no PCM, microphone or volume driver added.
- Manual checks: open speaker icon with sounds enabled and disabled; verify report and preview. Compilation and runtime not verified.
