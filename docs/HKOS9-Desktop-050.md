# Patch 050
Desktop background context menu: Process Manager launches the existing Task Manager via the same action as Ctrl+Shift+Esc. Mouse and keyboard dispatch share the action. Compact boot stage tiles now show stage names; where height permits they also show textual status, otherwise status is conveyed by color. Existing seven-stage progress unchanged.
Manual checks: right-click desktop, select Process Manager; repeat using arrow keys and Enter; check process list and refresh; boot at 640x480 and 1024x768. Rust build and runtime not tested. No new hardware drivers.
