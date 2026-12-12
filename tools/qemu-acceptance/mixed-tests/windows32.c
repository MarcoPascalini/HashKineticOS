__declspec(dllimport) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) void* __stdcall GetStdHandle(int);
__declspec(dllimport) int __stdcall WriteFile(void*,const void*,unsigned,unsigned*,void*);
void mainCRTStartup(void) {
    static const char msg[]="WIN32 PASS\r\n";
    unsigned n=0;
    if (!WriteFile(GetStdHandle(-11),msg,sizeof(msg)-1,&n,0)||n!=sizeof(msg)-1) ExitProcess(1);
    ExitProcess(0);
}
