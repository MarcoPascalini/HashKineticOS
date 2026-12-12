# Audio patch 048
Taskbar speaker opens detected audio controller report. Appearance > System sounds still toggles effects. Disabling clears queued effects and interrupts playback at the next 10 ms sleep boundary (scheduler dependent). No PCM driver, microphone or volume control is implemented. Rust build not tested.
