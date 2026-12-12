/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS Windows GUI probe: a real PE32+ GUI-subsystem program (no CRT) using user32/gdi32 the way classic
   Win32 programs do - RegisterClassEx, CreateWindowEx, a BUTTON child, message loop, WM_PAINT with GDI,
   a timer, keyboard input, MessageBox and WM_CLOSE/WM_DESTROY. Progress goes to OutputDebugStringA. */
typedef unsigned long DWORD; typedef unsigned int UINT; typedef int BOOL; typedef void *HANDLE; typedef HANDLE HWND, HDC, HBRUSH, HINSTANCE, HGDIOBJ;
typedef unsigned long long WPARAM; typedef long long LPARAM, LRESULT;
#define IMP __declspec(dllimport)
typedef LRESULT (*WNDPROC)(HWND, UINT, WPARAM, LPARAM);
typedef struct { UINT cbSize, style; WNDPROC lpfnWndProc; int cbClsExtra, cbWndExtra; HINSTANCE hInstance; HANDLE hIcon, hCursor; HBRUSH hbrBackground; const char *lpszMenuName, *lpszClassName; HANDLE hIconSm; } WNDCLASSEXA;
typedef struct { HWND hwnd; UINT message; WPARAM wParam; LPARAM lParam; DWORD time; long x, y; DWORD lPrivate; } MSG;
typedef struct { long left, top, right, bottom; } RECT;
typedef struct { HDC hdc; BOOL fErase; RECT rcPaint; BOOL fRestore, fIncUpdate; unsigned char rgb[32]; } PAINTSTRUCT;
IMP unsigned short __stdcall RegisterClassExA(const WNDCLASSEXA *); IMP HWND __stdcall CreateWindowExA(DWORD, const char *, const char *, DWORD, int, int, int, int, HWND, HANDLE, HINSTANCE, void *);
IMP BOOL __stdcall ShowWindow(HWND, int); IMP BOOL __stdcall UpdateWindow(HWND); IMP BOOL __stdcall GetMessageA(MSG *, HWND, UINT, UINT);
IMP BOOL __stdcall TranslateMessage(const MSG *); IMP LRESULT __stdcall DispatchMessageA(const MSG *); IMP LRESULT __stdcall DefWindowProcA(HWND, UINT, WPARAM, LPARAM);
IMP void __stdcall PostQuitMessage(int); IMP HDC __stdcall BeginPaint(HWND, PAINTSTRUCT *); IMP BOOL __stdcall EndPaint(HWND, const PAINTSTRUCT *);
IMP int __stdcall FillRect(HDC, const RECT *, HBRUSH); IMP BOOL __stdcall GetClientRect(HWND, RECT *); IMP int __stdcall DrawTextA(HDC, const char *, int, RECT *, UINT);
IMP int __stdcall MessageBoxA(HWND, const char *, const char *, UINT); IMP BOOL __stdcall InvalidateRect(HWND, const RECT *, BOOL);
IMP unsigned long long __stdcall SetTimer(HWND, unsigned long long, UINT, void *); IMP BOOL __stdcall KillTimer(HWND, unsigned long long);
IMP BOOL __stdcall SetWindowTextA(HWND, const char *); IMP HANDLE __stdcall LoadCursorA(HINSTANCE, const char *);
IMP long long __stdcall SetWindowLongPtrA(HWND, int, long long); IMP long long __stdcall GetWindowLongPtrA(HWND, int);
IMP HBRUSH __stdcall CreateSolidBrush(DWORD); IMP HGDIOBJ __stdcall SelectObject(HDC, HGDIOBJ); IMP BOOL __stdcall DeleteObject(HGDIOBJ);
IMP BOOL __stdcall Rectangle(HDC, int, int, int, int); IMP BOOL __stdcall TextOutA(HDC, int, int, const char *, int); IMP DWORD __stdcall SetTextColor(HDC, DWORD);
IMP int __stdcall SetBkMode(HDC, int); IMP BOOL __stdcall MoveToEx(HDC, int, int, void *); IMP BOOL __stdcall LineTo(HDC, int, int); IMP HANDLE __stdcall CreatePen(int, int, DWORD);
IMP DWORD __stdcall GetPixel(HDC, int, int);
IMP void __stdcall OutputDebugStringA(const char *); IMP HINSTANCE __stdcall GetModuleHandleA(const char *); IMP void __stdcall ExitProcess(UINT);
#define RGB(r,g,b) ((DWORD)((r) | ((g) << 8) | ((b) << 16)))
static int ticks, chars, paints; static char last = '-'; static HWND button;
static void say(const char *s) { OutputDebugStringA(s); }
static LRESULT wndproc(HWND h, UINT m, WPARAM w, LPARAM l) {
    switch (m) {
    case 1: /* WM_CREATE */ say("GUI WM_CREATE"); SetWindowLongPtrA(h, -21, 0x1234);
        button = CreateWindowExA(0, "BUTTON", "Say hello", 0x50000000, 20, 230, 140, 34, h, (HANDLE)101, 0, 0);
        SetTimer(h, 7, 100, 0); return 0;
    case 0x0F: { /* WM_PAINT */
        PAINTSTRUCT ps; HDC dc = BeginPaint(h, &ps); RECT r; GetClientRect(h, &r);
        HBRUSH band = CreateSolidBrush(RGB(59, 130, 246)); RECT top = { 0, 0, r.right, 60 }; FillRect(dc, &top, band); DeleteObject(band);
        SetBkMode(dc, 1); SetTextColor(dc, RGB(255, 255, 255)); RECT t = top; DrawTextA(dc, "Win32 GUI on HashKineticOS - no Wine", -1, &t, 0x25);
        HBRUSH green = CreateSolidBrush(RGB(16, 185, 129)); HGDIOBJ old = SelectObject(dc, green); HANDLE pen = CreatePen(0, 2, RGB(17, 24, 39)); SelectObject(dc, pen);
        Rectangle(dc, 20, 80, 200, 200); SelectObject(dc, old); DeleteObject(green); MoveToEx(dc, 220, 80, 0); LineTo(dc, 400, 200);
        SetTextColor(dc, RGB(17, 24, 39)); char line[64] = "ticks=00 keys=00 last=-"; line[6] = '0' + ticks / 10 % 10; line[7] = '0' + ticks % 10; line[14] = '0' + chars / 10 % 10; line[15] = '0' + chars % 10; line[22] = last;
        TextOutA(dc, 220, 220, line, 23);
        int ok = GetPixel(dc, 100, 140) == RGB(16, 185, 129) && GetPixel(dc, 5, 5) == RGB(59, 130, 246);
        EndPaint(h, &ps); if (paints++ == 0) say(ok ? "GUI WM_PAINT drawn (pixels verified)" : "GUI WM_PAINT pixels WRONG"); return 0; }
    case 0x113: /* WM_TIMER */ if (w == 7 && ++ticks == 3) { say("GUI WM_TIMER x3"); KillTimer(h, 7); } InvalidateRect(h, 0, 1); return 0;
    case 0x102: /* WM_CHAR */ chars++; last = (char)w; say(w == 'h' ? "GUI WM_CHAR h" : "GUI WM_CHAR other"); if (w == 'h') SetWindowTextA(h, "HKOS Win32 probe - typed h"); InvalidateRect(h, 0, 1);
        if (w == 13) { int r = MessageBoxA(h, "Hello from a native Windows GUI program on HKOS.", "HKOS Win32 probe", 1); say(r == 1 ? "GUI MessageBox OK" : "GUI MessageBox Cancel"); } return 0;
    case 0x111: /* WM_COMMAND */ if ((w & 0xFFFF) == 101) say("GUI WM_COMMAND button"); return 0;
    case 2: /* WM_DESTROY */ say(GetWindowLongPtrA(h, -21) == 0x1234 ? "GUI WM_DESTROY userdata ok" : "GUI WM_DESTROY userdata lost"); PostQuitMessage(5); return 0;
    }
    return DefWindowProcA(h, m, w, l);
}
int WinMainCRTStartup(void) {
    WNDCLASSEXA wc = { sizeof wc, 3, wndproc, 0, 0, GetModuleHandleA(0), 0, LoadCursorA(0, (const char *)32512), (HBRUSH)6, 0, "HKProbe", 0 };
    if (!RegisterClassExA(&wc)) { say("GUI RegisterClassEx FAILED"); ExitProcess(1); }
    HWND h = CreateWindowExA(0, "HKProbe", "HKOS Win32 probe", 0x00CF0000, (int)0x80000000, 0, 480, 300, 0, 0, wc.hInstance, 0);
    if (!h) { say("GUI CreateWindowEx FAILED"); ExitProcess(2); }
    ShowWindow(h, 5); UpdateWindow(h);
    MSG m; while (GetMessageA(&m, 0, 0, 0) > 0) { TranslateMessage(&m); DispatchMessageA(&m); }
    say("GUI message loop ended"); return (int)m.wParam;
}
