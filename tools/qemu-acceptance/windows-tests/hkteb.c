/* Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you. */
/* Test real x64 GS access and TEB fields across scheduler switches. */
typedef unsigned long DWORD;
typedef void *HANDLE;
typedef unsigned long long U64;
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD);
__declspec(dllimport) int __stdcall WriteConsoleA(HANDLE, const void *, DWORD, DWORD *, void *);
__declspec(dllimport) DWORD __stdcall GetCurrentProcessId(void);
__declspec(dllimport) void __stdcall Sleep(DWORD);
unsigned __int64 __readgsqword(unsigned long);
#pragma intrinsic(__readgsqword)
static void put(const char *s, DWORD n) { DWORD written; WriteConsoleA(GetStdHandle((DWORD)-11), s, n, &written, 0); }
int mainCRTStartup(void) {
    volatile unsigned local = 1;
    U64 teb = __readgsqword(0x30);
    if (!teb) { put("TEB BAD\n", 8); return 1; }
    U64 *p = (U64 *)teb;
    U64 stack = (U64)&local;
    int ok = p[6] == teb && p[1] > stack && p[2] <= stack && p[8] == GetCurrentProcessId() && p[9] != 0 && p[12] != 0;
    for (int i = 0; i < 80; ++i) { Sleep(2); ok &= __readgsqword(0x30) == teb && p[8] == GetCurrentProcessId(); }
    if (ok) { put("TEB SWITCH OK\n", 14); return 0; }
    put("TEB BAD\n", 8); return 1;
}
