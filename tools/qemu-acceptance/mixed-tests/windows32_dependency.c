static volatile int value;
int __stdcall DllMain(void *module, unsigned reason, void *reserved) { (void)module; (void)reserved; if(reason==1) value=41; return 1; }
__declspec(dllexport) int __cdecl answer(void) { return value+1; }
