__declspec(dllimport) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) unsigned __stdcall GetProcessId(void *);
static unsigned fsread(unsigned offset) { unsigned v; __asm__ volatile("movl %%fs:(%1), %0":"=r"(v):"r"(offset)); return v; }
void mainCRTStartup(void) {
 unsigned teb=fsread(0x18), peb=fsread(0x30);
 if (!teb || !peb || fsread(0)!=0xffffffffu || fsread(0x20)!=GetProcessId((void*)-1) || !fsread(0x24)) ExitProcess(1);
 if (*(volatile unsigned *)(teb+0x18)!=teb || !*(volatile unsigned *)(peb+8)) ExitProcess(2);
 ExitProcess(0);
}
