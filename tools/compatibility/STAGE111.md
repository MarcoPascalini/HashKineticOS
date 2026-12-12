# Stage 111
Adds loaded DLL handle lookup and DisableThreadLibraryCalls for external modules without static TLS. Notification guards consult kernel state before each worker callback. No loader lock or runtime qualification. ANSI lookup supports ASCII names; Unicode lookup uses UTF-16. Kernel compilation unverified.
