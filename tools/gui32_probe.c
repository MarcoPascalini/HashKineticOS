// Win32 desktop integration probe (PE32/WOW64). Build with x86 MSVC tools, without a CRT.
// Exercises HWND lifecycle, WM_CREATE/WM_SHOWWINDOW/WM_MOVE/WM_SIZE, close veto,
// owned modal dialog enable/disable, WS_EX_LAYERED alpha/colorkey, partial dirty-rect
// InvalidateRect, hide/restore repaint, and repeated open/close surface reclamation.
#define WIN32_LEAN_AND_MEAN
#include <windows.h>

static void fail(UINT code) { ExitProcess(code); }

static BOOL g_created = FALSE;
static BOOL g_vetoed_close = FALSE;
static int g_show_count = 0;

static LRESULT CALLBACK probe_wndproc(HWND hwnd, UINT msg, WPARAM wp, LPARAM lp) {
    if (msg == WM_CREATE) {
        g_created = TRUE;
        return 0;
    }
    if (msg == WM_SHOWWINDOW) {
        g_show_count++;
        return 0;
    }
    if (msg == WM_CLOSE) {
        if (!g_vetoed_close) {
            g_vetoed_close = TRUE;
            return 0; // Veto first close request: window must stay alive.
        }
        DestroyWindow(hwnd);
        return 0;
    }
    return DefWindowProcA(hwnd, msg, wp, lp);
}

static void run_lifecycle_and_reclaim_checks(void) {
    WNDCLASSEXA wc;
    volatile unsigned char *p = (volatile unsigned char *)&wc;
    for (unsigned int i = 0; i < sizeof(wc); ++i) p[i] = 0;
    wc.cbSize = sizeof(wc);
    wc.lpfnWndProc = probe_wndproc;
    wc.lpszClassName = "HKOSProbe32";
    if (!RegisterClassExA(&wc)) fail(20);

    // 1. Repeated open/close cycles with WS_EX_LAYERED, dirty rect, hide/restore, focus.
    for (int i = 0; i < 16; ++i) {
        HWND tmp = CreateWindowExA(WS_EX_LAYERED, "HKOSProbe32", "Cycle", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            40 + i * 2, 40 + i * 2, 180, 120, NULL, NULL, NULL, NULL);
        if (!tmp || !IsWindow(tmp) || !IsWindowVisible(tmp)) fail(21);
        if (!SetLayeredWindowAttributes(tmp, RGB(255, 0, 255), 180, LWA_ALPHA | LWA_COLORKEY)) fail(22);
        COLORREF key = 0;
        BYTE alpha = 0;
        DWORD flags = 0;
        if (!GetLayeredWindowAttributes(tmp, &key, &alpha, &flags)) fail(23);
        if (key != RGB(255, 0, 255) || alpha != 180 || flags != (LWA_ALPHA | LWA_COLORKEY)) fail(24);

        RECT dirty = { 8, 8, 64, 48 };
        if (!InvalidateRect(tmp, &dirty, FALSE)) fail(25);
        ShowWindow(tmp, SW_HIDE);
        if (IsWindowVisible(tmp)) fail(26);
        ShowWindow(tmp, SW_RESTORE);
        if (!IsWindowVisible(tmp)) fail(27);
        SetFocus(tmp);
        if (GetFocus() != tmp) fail(28);
        if (!DestroyWindow(tmp) || IsWindow(tmp)) fail(29);
    }
    if (!g_created) fail(30);

    // 2. Owned modal dialog + close veto check.
    HWND owner = CreateWindowExA(0, "HKOSProbe32", "Owner", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        80, 80, 260, 140, NULL, NULL, NULL, NULL);
    if (!owner) fail(31);
    HWND dlg = CreateWindowExA(0, "STATIC", "Modal", WS_OVERLAPPEDWINDOW | WS_VISIBLE,
        100, 100, 160, 90, owner, NULL, NULL, NULL);
    if (!dlg || GetParent(dlg) != owner) fail(32);
    EnableWindow(owner, FALSE);
    if (IsWindowEnabled(owner)) fail(33);
    if (!DestroyWindow(dlg) || IsWindow(dlg)) fail(34);
    EnableWindow(owner, TRUE);
    if (!IsWindowEnabled(owner)) fail(35);

    // First WM_CLOSE is vetoed; owner must remain a valid window.
    SendMessageA(owner, WM_CLOSE, 0, 0);
    if (!g_vetoed_close || !IsWindow(owner)) fail(36);
    // Second WM_CLOSE destroys the window.
    SendMessageA(owner, WM_CLOSE, 0, 0);
    if (IsWindow(owner)) fail(37);
}

void entry(void) {
    run_lifecycle_and_reclaim_checks();

    HWND h = CreateWindowExA(0, "STATIC", "HKOS x86 GDI", WS_OVERLAPPEDWINDOW,
        110, 150, 360, 180, NULL, NULL, NULL, NULL);
    if (!h) fail(10);
    ShowWindow(h, SW_SHOW);
    if (!MoveWindow(h, 160, 180, 420, 200, TRUE)) fail(11);
    MSG msg;
    BOOL painted = FALSE;
    while (GetMessageA(&msg, NULL, 0, 0) > 0) {
        if (msg.hwnd != h) continue;
        if (msg.message == WM_PAINT) {
            PAINTSTRUCT ps;
            HDC dc = BeginPaint(h, &ps);
            if (!dc) fail(12);
            RECT rect;
            if (!GetClientRect(h, &rect)) fail(13);
            HBRUSH blue = CreateSolidBrush(RGB(22, 79, 159));
            if (!blue || !FillRect(dc, &rect, blue)) fail(14);
            if (!TextOutA(dc, 28, 36, "Win32 on HKOS", 13)) fail(15);
            if (!TextOutA(dc, 28, 74, "Press Escape to close", 21)) fail(16);
            DeleteObject(blue);
            if (!EndPaint(h, &ps)) fail(17);
            painted = TRUE;
        } else if (msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE) {
            if (!painted || !DestroyWindow(h)) fail(18);
            ExitProcess(0);
        }
    }
    fail(19);
}
