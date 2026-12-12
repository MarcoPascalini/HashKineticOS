# Stage 133
Names legacy x86 TEB exception, GDI batch, client identity and OpenGL fields. Initializes RealClientId for initial and worker threads before publication. Adds offset assertions and PE32 fixture check. GDI/OpenGL fields remain zero; no GUI service or SEH implementation is implied. FS switching unchanged. Rust and guest tests not run.
