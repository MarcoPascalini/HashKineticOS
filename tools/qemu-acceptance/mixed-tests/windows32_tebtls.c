typedef unsigned U;
#define API __declspec(dllimport) __stdcall
void API ExitProcess(U); void API Sleep(U); U API TlsAlloc(void); U API TlsFree(U); U API TlsGetValue(U); U API TlsSetValue(U,U); U API CreateThread(void*,U,U(__stdcall*)(void*),void*,U,U*);
static volatile U done,bad; static U slots[65];
static U fs(U off){U x; __asm__ volatile("movl %%fs:(%1),%0":"=r"(x):"r"(off):"memory");return x;}
static volatile U *slot(U i){return i<64?(volatile U*)(fs(0x18)+0xe10+4*i):(volatile U*)(fs(0xf94)+4*(i-64));}
static U bitmap(U i){volatile U *p=(volatile U*)fs(0x30);volatile U *b=(volatile U*)p[(i<64?0x3c:0x150)/4];U k=i<64?i:i-64;if(b[0]!=(i<64?64:1024))ExitProcess(5);return (((volatile U*)b[1])[k/32]>>(k%32))&1;}
static U __stdcall worker(void *arg){(void)arg;for(U j=0;j<65;j++){U i=slots[j];if(TlsGetValue(i)||*slot(i))bad=1;*slot(i)=j+200;if(TlsGetValue(i)!=j+200)bad=1;}done=1;return 0;}
void mainCRTStartup(void){for(U j=0;j<65;j++){U i=TlsAlloc();if(i!=j||!bitmap(i)||!TlsSetValue(i,j+1)||*slot(i)!=j+1)ExitProcess(1);slots[j]=i;}if(!CreateThread(0,0,worker,0,0,0))ExitProcess(2);for(U j=0;j<200&&!done;j++)Sleep(10);if(!done||bad)ExitProcess(3);for(U j=0;j<65;j++){if(TlsGetValue(j)!=j+1||!TlsFree(j)||*slot(j)||bitmap(j))ExitProcess(4);}ExitProcess(0);}
