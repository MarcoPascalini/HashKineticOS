# 017AF build fix
Use the format! macro re-exported by hkos_rt::* rather than an unresolved alloc::format! path. No behavioral changes. Compilation not executed in this environment.
