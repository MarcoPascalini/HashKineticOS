static volatile int initialized;
int DllMain(void *module, unsigned reason, void *reserved) {
    if (reason == 1) initialized = module && reserved ? 17 : -100;
    return 1;
}
__declspec(dllexport) int hkos_answer(int x) { return x + initialized; }
