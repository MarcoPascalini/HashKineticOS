typedef unsigned U;
#define API __declspec(dllimport) __stdcall
void API ExitProcess(U); void API ExitThread(U); void API Sleep(U); void API SetLastError(U); U API GetLastError(void); U API GetCurrentThreadId(void); U API CreateThread(void*,U,U(__stdcall*)(void*),void*,U,U*);
U API WaitForSingleObject(U,U); U API GetExitCodeThread(U,U*); U API CloseHandle(U);
U API DuplicateHandle(U,U,U,U*,U,U,U); U API GetThreadId(U);
static U fsread(U o){U x; __asm__ volatile("movl %%fs:(%1),%0":"=r"(x):"r"(o));return x;}
U API FlsAlloc(void (__stdcall*)(void*)); U API FlsSetValue(U,void*); U API FlsGetValue(U); U API FlsFree(U);
static U main_teb,main_peb,slot;
static volatile U cleaned[4];
static void __stdcall cleanup(void* v){U n=(U)v;if(n>=40&&n<44&&fsread(0x30)==main_peb&&fsread(0x18)!=main_teb&&FlsGetValue(slot)==0)cleaned[n-40]=1;}
static U __stdcall worker(void *arg){U n=(U)arg,x=fsread(0x18);if(fsread(0xf10)!=x+0xf10||fsread(0xf14)!=x+0xf10)return 97;if(!FlsSetValue(slot,arg))return 96;SetLastError(n);for(U i=0;i<32;i++){Sleep(1);if(fsread(0x18)!=x||fsread(0x30)!=main_peb||fsread(0x24)!=GetCurrentThreadId()||GetLastError()!=n||x==main_teb)return 99;__asm__ volatile("xor %%eax,%%eax; mov %%ax,%%fs":::"eax","memory");if(GetLastError()!=n||fsread(0x18)!=x)return 98;}if(n&1)ExitThread(n);return n;}
void mainCRTStartup(void){U handles[4],tid,code;main_teb=fsread(0x18);main_peb=fsread(0x30);slot=FlsAlloc(cleanup);if(slot==~0U)ExitProcess(4);SetLastError(456);for(U i=0;i<4;i++){handles[i]=CreateThread(0,0,worker,(void*)(i+40),0,&tid);if(!handles[i]||GetThreadId(handles[i])!=tid)ExitProcess(1);U alias;if(!DuplicateHandle(~0U,handles[i],~0U,&alias,0,0,2)||alias==handles[i]||!CloseHandle(handles[i]))ExitProcess(3);handles[i]=alias;}for(U i=0;i<4;i++){if(WaitForSingleObject(handles[i],10000)!=0||!GetExitCodeThread(handles[i],&code)||code!=i+40||!cleaned[i]||!CloseHandle(handles[i]))ExitProcess(2);}if(!FlsFree(slot))ExitProcess(5);ExitProcess(GetLastError()!=456||fsread(0x18)!=main_teb);}
