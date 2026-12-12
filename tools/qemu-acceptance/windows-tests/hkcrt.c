/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS Windows console probe #2: msvcrt (printf family, stdio, strings, startup/atexit) and the newer kernel32
   calls (directories, find, environment, module/current paths, code pages, TLS, GetProcAddress). */
typedef unsigned long DWORD; typedef int BOOL; typedef void *HANDLE; typedef unsigned short WCHAR; typedef unsigned long long size_t;
#define IMP __declspec(dllimport)
typedef struct { char opaque[48]; } FILE; /* msvcrt FILE is 48 bytes on x64 */
IMP int printf(const char *, ...); IMP int sprintf(char *, const char *, ...); IMP int snprintf(char *, size_t, const char *, ...);
IMP size_t strlen(const char *); IMP int strcmp(const char *, const char *); IMP char *strstr(const char *, const char *); IMP char *_strdup(const char *);
IMP void *malloc(size_t); IMP void free(void *); IMP void *realloc(void *, size_t); IMP void *memset(void *, int, size_t); IMP void *memcpy(void *, const void *, size_t);
IMP long strtol(const char *, char **, int); IMP int atoi(const char *); IMP char *getenv(const char *); IMP int atexit(void (*)(void)); IMP void exit(int);
IMP FILE *fopen(const char *, const char *); IMP int fclose(FILE *); IMP int fprintf(FILE *, const char *, ...); IMP char *fgets(char *, int, FILE *); IMP size_t fwrite(const void *, size_t, size_t, FILE *);
IMP int fseek(FILE *, long, int); IMP long ftell(FILE *); IMP int remove(const char *); IMP FILE *__iob_func(void); IMP int puts(const char *);
IMP int __getmainargs(int *, char ***, char ***, int, void *); IMP void _initterm(void (**)(void), void (**)(void));
IMP BOOL __stdcall CreateDirectoryA(const char *, void *); IMP BOOL __stdcall RemoveDirectoryA(const char *); IMP DWORD __stdcall GetFileAttributesA(const char *);
IMP HANDLE __stdcall FindFirstFileA(const char *, void *); IMP BOOL __stdcall FindNextFileA(HANDLE, void *); IMP BOOL __stdcall FindClose(HANDLE);
IMP BOOL __stdcall SetEnvironmentVariableA(const char *, const char *); IMP DWORD __stdcall GetEnvironmentVariableA(const char *, char *, DWORD);
IMP DWORD __stdcall GetModuleFileNameA(HANDLE, char *, DWORD); IMP DWORD __stdcall GetCurrentDirectoryA(DWORD, char *); IMP BOOL __stdcall SetCurrentDirectoryA(const char *);
IMP int __stdcall MultiByteToWideChar(unsigned, DWORD, const char *, int, WCHAR *, int); IMP int __stdcall WideCharToMultiByte(unsigned, DWORD, const WCHAR *, int, char *, int, const char *, BOOL *);
IMP DWORD __stdcall TlsAlloc(void); IMP BOOL __stdcall TlsSetValue(DWORD, void *); IMP void *__stdcall TlsGetValue(DWORD);
IMP HANDLE __stdcall LoadLibraryA(const char *); IMP void *__stdcall GetProcAddress(HANDLE, const char *); IMP DWORD __stdcall GetLastError(void);
IMP BOOL __stdcall MoveFileA(const char *, const char *); IMP void __stdcall GetSystemInfo(void *); IMP void __stdcall GetLocalTime(void *);
int _fltused;
static void check(const char *n, int ok) { printf("CRT %s %s\n", n, ok ? "OK" : "BAD"); }
static int inited; static void init1(void) { inited += 1; } static void init2(void) { inited += 10; }
static void (*inits[])(void) = { init1, 0, init2 };
static void bye(void) { printf("CRT atexit handler ran\n"); }
int mainCRTStartup(void) {
    int argc; char **argv, **envp; __getmainargs(&argc, &argv, &envp, 0, 0);
    _initterm(inits, inits + 3); check("_initterm ran constructors", inited == 11);
    printf("CRT argc=%d argv1=%s\n", argc, argc > 1 ? argv[1] : "(none)");
    check("__getmainargs splits quoted arguments", argc == 3 && strcmp(argv[2], "two words") == 0);
    char buf[128]; sprintf(buf, "%5d|%-4s|%08.3f|%x|%lld|%c|%%", 42, "ab", 3.14159, 255, -1234567890123LL, 'Z');
    printf("CRT sprintf=[%s]\n", buf); check("printf formatting", strcmp(buf, "   42|ab  |0003.142|ff|-1234567890123|Z|%") == 0);
    check("snprintf truncates", snprintf(buf, 5, "%s", "truncated") == 9 && strcmp(buf, "trun") == 0);
    char *end; check("strtol hex + end pointer", strtol("0x1F rest", &end, 0) == 31 && strcmp(end, " rest") == 0 && atoi("-17") == -17);
    char *d = _strdup("duplicate"); char *m = malloc(10); memcpy(m, "123456789", 10); m = realloc(m, 5000); memset(m + 9, 'x', 100);
    check("malloc/realloc/_strdup/memset", strcmp(d, "duplicate") == 0 && m[0] == '1' && m[8] == '9' && m[108] == 'x' && strlen(d) == 9); free(d); free(m);
    check("getenv USERPROFILE", getenv("USERPROFILE") && strstr(getenv("USERPROFILE"), "home"));
    SetEnvironmentVariableA("HKOS_TEST", "value1"); char ev[32]; check("Set/GetEnvironmentVariable", GetEnvironmentVariableA("HKOS_TEST", ev, 32) == 6 && strcmp(ev, "value1") == 0);
    FILE *f = fopen("C:\\home\\user\\crt.txt", "w"); fprintf(f, "line one %d\nline two\n", 1); fclose(f);
    f = fopen("C:\\home\\user\\crt.txt", "r"); char l1[64], l2[64]; fgets(l1, 64, f); fgets(l2, 64, f); fseek(f, 0, 2); long sz = ftell(f); fclose(f);
    check("fopen/fprintf/fgets/fseek/ftell", strcmp(l1, "line one 1\n") == 0 && strcmp(l2, "line two\n") == 0 && sz == 20);
    fwrite("stdout via FILE\n", 1, 16, &__iob_func()[1]);
    check("CreateDirectory + attributes", CreateDirectoryA("C:\\home\\user\\crtdir", 0) && GetFileAttributesA("C:\\home\\user\\crtdir") == 0x10);
    check("MoveFile into directory", MoveFileA("C:\\home\\user\\crt.txt", "C:\\home\\user\\crtdir\\moved.txt") && GetFileAttributesA("C:\\home\\user\\crt.txt") == 0xFFFFFFFF);
    unsigned char fd[600]; HANDLE fh = FindFirstFileA("C:\\home\\user\\crtdir\\*.txt", fd); int found = fh != (HANDLE)-1 && strcmp((char *)fd + 44, "moved.txt") == 0;
    check("FindFirstFile wildcard", found && !FindNextFileA(fh, fd) && GetLastError() == 18); FindClose(fh);
    check("remove + RemoveDirectory", remove("C:\\home\\user\\crtdir\\moved.txt") == 0 && RemoveDirectoryA("C:\\home\\user\\crtdir"));
    char path[260]; GetModuleFileNameA(0, path, 260); check("GetModuleFileName", strstr(path, "hkcrt.exe") != 0);
    SetCurrentDirectoryA("C:\\tmp"); GetCurrentDirectoryA(260, path); check("Set/GetCurrentDirectory", strcmp(path, "C:\\tmp") == 0);
    WCHAR wb[16]; char nb[16]; int nw = MultiByteToWideChar(65001, 0, "h\xc3\xa9llo", -1, wb, 16); int nn = WideCharToMultiByte(65001, 0, wb, -1, nb, 16, 0, 0);
    check("UTF-8 <-> UTF-16 round trip", nw == 6 && wb[1] == 0xE9 && nn == 7 && strcmp(nb, "h\xc3\xa9llo") == 0);
    DWORD t = TlsAlloc(); TlsSetValue(t, (void *)0x55); check("TLS slots", TlsGetValue(t) == (void *)0x55);
    HANDLE k32 = LoadLibraryA("KERNEL32.DLL"); DWORD (__stdcall *gle)(void) = (DWORD (__stdcall *)(void))GetProcAddress(k32, "GetLastError");
    check("LoadLibrary + GetProcAddress (implemented)", k32 && gle && gle() == GetLastError());
    check("GetProcAddress unknown -> NULL", GetProcAddress(k32, "NoSuchFunctionInHKOS") == 0 && GetLastError() == 127);
    check("LoadLibrary unknown DLL -> NULL", LoadLibraryA("notthere.dll") == 0 && GetLastError() == 126);
    unsigned short st[8]; GetLocalTime(st); check("GetLocalTime plausible", st[0] >= 2020 && st[1] >= 1 && st[1] <= 12);
    unsigned char si[48]; GetSystemInfo(si); check("GetSystemInfo page size", *(DWORD *)(si + 4) == 4096);
    atexit(bye); puts("CRT DONE"); exit(9);
}
