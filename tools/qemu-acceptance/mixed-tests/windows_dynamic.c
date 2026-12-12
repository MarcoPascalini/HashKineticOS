__declspec(dllimport) unsigned long long GetTickCount64(void);
static void busy(void) { unsigned long long start=GetTickCount64(); volatile unsigned long x=1; while(GetTickCount64()-start<3000) { for(unsigned i=0;i<10000;i++) x=x*1664525u+1013904223u; } }
__declspec(dllimport) int hkos_answer(int);
__declspec(dllimport) void *GetStdHandle(unsigned long);
__declspec(dllimport) int WriteFile(void *,const void *,unsigned long,unsigned long *,void *);
__declspec(dllimport) void Sleep(unsigned long);
__declspec(dllimport) void ExitProcess(unsigned int);
void mainCRTStartup(void) { busy();
 for(int i=0;i<5;i++){ unsigned long n=0; if(hkos_answer(i)!=i+17) ExitProcess(2); if(!WriteFile(GetStdHandle((unsigned long)-11),"WIN_DLL PASS\n",13,&n,0)||n!=13) ExitProcess(3); Sleep(1000); } ExitProcess(0);
}
