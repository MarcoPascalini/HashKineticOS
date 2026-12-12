# Patch 027 — source provenance

Reuse source-baseline.py to hash the canonical LF-joined JSON inventory, before and after the shared build. Embed the digest in kernel serial output and System Information; bind it to the build receipt and package BUILD-INFO. Git is optional; missing HEAD is not an error. Package checks source and kernel hash before publication. This is provenance, not a signature. Existing source inventory exclusions apply. Windows build and package execution pending; user reported all four release compilations and preview publication before this patch.
