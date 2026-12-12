# 017Q — shared foreground arbitration
Native and Linux foreground claims now serialize under the same lock. Linux job keys and graphical Stop capture a target group at submission; the Linux worker also checks for empty foreground groups periodically. Native startup checks interrupt generation before each stage, and collection checks interrupts before returning on completed children.

Limitations: single physical console, single pending Linux signal slot (events can coalesce/overwrite), no complete POSIX controlling-terminal/session authorization, no native suspend/resume. Linux source is taken from HKOS8.zip Release baseline. Compile and VM tests not performed. Test native and Linux competing claims, Ctrl+C during startup, Linux Stop and idle Stop in VM.
