static volatile int initialized;
int DllMain(void *module,unsigned reason,void *reserved) {
    if (reason==1) { if (!module || reserved || initialized) return 0; initialized=17; }
    return 1;
}
__declspec(dllexport) int hkos_answer(int x) { return x+initialized; }
