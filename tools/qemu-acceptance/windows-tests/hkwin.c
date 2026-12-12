/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS Windows personality probe: a real PE32+ console program (no CRT) that uses kernel32 the way
   Windows programs do. Built with clang + lld-link against kernel32 import stubs; runs on HKOS without Wine. */
typedef unsigned long DWORD; typedef int BOOL; typedef void *HANDLE; typedef unsigned long long SIZE_T; typedef unsigned short WCHAR;
#define IMP __declspec(dllimport)
IMP HANDLE __stdcall GetStdHandle(DWORD); IMP BOOL __stdcall WriteConsoleA(HANDLE, const void *, DWORD, DWORD *, void *);
IMP BOOL __stdcall WriteConsoleW(HANDLE, const WCHAR *, DWORD, DWORD *, void *);
IMP BOOL __stdcall WriteFile(HANDLE, const void *, DWORD, DWORD *, void *); IMP BOOL __stdcall ReadFile(HANDLE, void *, DWORD, DWORD *, void *);
IMP char *__stdcall GetCommandLineA(void); IMP HANDLE __stdcall CreateFileA(const char *, DWORD, DWORD, void *, DWORD, DWORD, HANDLE);
IMP BOOL __stdcall CloseHandle(HANDLE); IMP DWORD __stdcall GetFileSize(HANDLE, DWORD *); IMP DWORD __stdcall GetLastError(void);
IMP BOOL __stdcall DeleteFileA(const char *); IMP HANDLE __stdcall GetProcessHeap(void); IMP void *__stdcall HeapAlloc(HANDLE, DWORD, SIZE_T);
IMP BOOL __stdcall HeapFree(HANDLE, DWORD, void *); IMP void *__stdcall VirtualAlloc(void *, SIZE_T, DWORD, DWORD);
IMP BOOL __stdcall VirtualFree(void *, SIZE_T, DWORD); IMP DWORD __stdcall GetTickCount(void); IMP void __stdcall Sleep(DWORD);
IMP void *__stdcall GetModuleHandleA(const char *); IMP DWORD __stdcall GetCurrentProcessId(void);
static HANDLE out;
static int len(const char *s) { int n = 0; while (s[n]) n++; return n; }
static void put(const char *s) { DWORD w; WriteConsoleA(out, s, len(s), &w, 0); }
static void num(unsigned long long v) { char b[24]; int i = 23; b[i] = 0; do { b[--i] = '0' + v % 10; v /= 10; } while (v); put(b + i); }
static void check(const char *name, int ok) { put("WIN "); put(name); put(ok ? " OK\n" : " BAD\n"); }
static const char *volatile g_table[] = { "relocated", "pointer", "table" }; /* absolute pointers: needs base relocations if moved */
int mainCRTStartup(void) {
    out = GetStdHandle((DWORD)-11);
    put("WIN hello from a Windows program on HKOS\n");
    char *cl = GetCommandLineA(); put("WIN cmdline="); put(cl); put("\n");
    int has = 0; for (int i = 0; cl[i]; i++) if (cl[i] == 'a' && cl[i + 1] == 'r' && cl[i + 2] == 'g' && cl[i + 3] == '1') has = 1;
    check("GetCommandLineA carries arguments", has);
    WCHAR wide[] = { 'W', 'I', 'N', ' ', 'u', 't', 'f', '1', '6', ' ', 0x00e9, '\n' }; DWORD w; WriteConsoleW(out, wide, 12, &w, 0);
    HANDLE f = CreateFileA("C:\\home\\user\\hkwin.txt", 0x40000000, 0, 0, 2, 0x80, 0);
    DWORD wr = 0; BOOL ok1 = f != (HANDLE)-1 && WriteFile(f, "written by kernel32", 19, &wr, 0); CloseHandle(f);
    f = CreateFileA("hkwin.txt", 0x80000000, 1, 0, 3, 0x80, 0); char buf[64]; DWORD rd = 0, hi = 0;
    DWORD sz = GetFileSize(f, &hi); BOOL ok2 = ReadFile(f, buf, 63, &rd, 0); CloseHandle(f); buf[rd] = 0;
    check("CreateFile/WriteFile/ReadFile round trip", ok1 && ok2 && wr == 19 && sz == 19 && rd == 19 && buf[0] == 'w' && buf[18] == '2');
    HANDLE g = CreateFileA("C:\\home\\user\\missing-file.txt", 0x80000000, 0, 0, 3, 0, 0);
    check("missing file -> INVALID_HANDLE_VALUE + ERROR_FILE_NOT_FOUND", g == (HANDLE)-1 && GetLastError() == 2);
    check("DeleteFileA", DeleteFileA("C:\\home\\user\\hkwin.txt"));
    HANDLE h = GetProcessHeap(); char *a = HeapAlloc(h, 8, 100), *b = HeapAlloc(h, 0, 5000);
    int z = 1; for (int i = 0; i < 100; i++) z &= a[i] == 0; for (int i = 0; i < 5000; i++) b[i] = (char)i;
    check("HeapAlloc zeroed + writable", a && b && z && b[4999] == (char)4999 && HeapFree(h, 0, a) && HeapFree(h, 0, b));
    unsigned char *v = VirtualAlloc(0, 1 << 20, 0x3000, 4); v[0] = 1; v[(1 << 20) - 1] = 2;
    check("VirtualAlloc RW 1 MiB", v && v[0] == 1 && v[(1 << 20) - 1] == 2 && VirtualFree(v, 0, 0x8000));
    check("VirtualAlloc refuses RWX (W^X)", VirtualAlloc(0, 4096, 0x3000, 0x40) == 0);
    DWORD t0 = GetTickCount(); Sleep(50); DWORD t1 = GetTickCount();
    check("Sleep/GetTickCount", t1 - t0 >= 40 && t1 - t0 < 2000);
    unsigned long long base = (unsigned long long)GetModuleHandleA(0);
    check("GetModuleHandle(NULL) + relocated pointer table", base != 0 && g_table[2][0] == 't' && (unsigned long long)g_table[0] > base);
    put("WIN pid="); num(GetCurrentProcessId()); put(" base="); num(base); put("\n");
    put("WIN DONE\n");
    return 7; /* returning from the entry point ends the process with this code */
}
