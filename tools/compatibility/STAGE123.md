Stage 123: guest-visible FLS circular list and historical high-water index.
List nodes are reconstructed from kernel worker metadata, not guest pointers.
Initial TEB remains mapped until process destruction. Reap publication is best effort if guest mappings fail. This is a default-fiber subset, not a complete NT FLS implementation. FS scheduler unchanged. Kernel compilation and guest tests not performed.
