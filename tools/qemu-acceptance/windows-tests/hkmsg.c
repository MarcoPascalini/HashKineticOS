/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* Calls a GUI function HKOS's Windows layer does not provide yet (TrackPopupMenu): must stop with a clear message. */
typedef void *HANDLE; typedef unsigned long DWORD;
__declspec(dllimport) int __stdcall TrackPopupMenu(HANDLE, unsigned, int, int, int, HANDLE, const void *);
__declspec(dllimport) HANDLE __stdcall GetStdHandle(DWORD); __declspec(dllimport) int __stdcall WriteConsoleA(HANDLE, const void *, DWORD, DWORD *, void *);
int mainCRTStartup(void) { DWORD w; WriteConsoleA(GetStdHandle((DWORD)-11), "WINMSG before\n", 14, &w, 0); TrackPopupMenu(0, 0, 0, 0, 0, 0, 0); return 0; }
