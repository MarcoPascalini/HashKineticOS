# Patch 015 — graphical terminal controls
Cumulative overlay of Patch 014. Adds clickable Smaller, Larger, Theme and Latest controls to the existing single-console terminal. Font size 10–22, default 14; Ctrl+plus/equal, Ctrl+minus and Ctrl+0. Theme switches output area between dark and light; preferences are volatile and shared by terminal views. Latest resets scrollback offset. `history FILTER` searches the existing 200-entry session history case-insensitively; `history` retains prior behavior. Profiles remain selectable with `shellmode universal|linux|dos|powershell`.

Manual VM checks (not executed): open terminal, click each control, verify font bounds, contrast and scrollback; test keyboard shortcuts; run `echo sample` then `history sample`; check previous shell commands. Resize terminal and test controls at narrow widths.

Not implemented: independent sessions/tabs, split panes, clipboard, ANSI parser, persistent settings, file explorer launch, output export. No compiler or VM verification in this environment.
