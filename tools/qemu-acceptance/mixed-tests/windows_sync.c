#define API __declspec(dllimport)
typedef unsigned long D;
typedef void *H;
API H CreateThread(void*,unsigned long long,D(*)(void*),void*,D,D*);
API D WaitForMultipleObjects(D,const H*,int,D);
API int GetExitCodeThread(H,D*),CloseHandle(H),WriteFile(H,const void*,D,D*,void*);
API H GetStdHandle(D);
API void ExitProcess(D),Sleep(D);
API void AcquireSRWLockExclusive(void*),ReleaseSRWLockExclusive(void*),WakeAllConditionVariable(void*);
API int SleepConditionVariableSRW(void*,void*,D,D);
API D GetLastError(void);
API H GetCurrentProcess(void),GetCurrentThread(void);
static void *lock, *cv;
static unsigned count;
static D worker(void *arg) {
 unsigned parity=(unsigned)(unsigned long long)arg;
 for(unsigned i=0;i<100;i++) {
  AcquireSRWLockExclusive(&lock);
  while((count&1)!=parity) if(!SleepConditionVariableSRW(&cv,&lock,5000,0)){ReleaseSRWLockExclusive(&lock);return 1;}
  count++; WakeAllConditionVariable(&cv); ReleaseSRWLockExclusive(&lock); Sleep(10);
 }
 return 0;
}
void mainCRTStartup(void){
 D n=0,c=0; H h[2];
 if(CloseHandle(GetCurrentProcess())||GetLastError()!=6) ExitProcess(5);
 if(CloseHandle(GetCurrentThread())||GetLastError()!=6) ExitProcess(6);
 AcquireSRWLockExclusive(&lock);
 if(SleepConditionVariableSRW(&cv,&lock,0,0)||GetLastError()!=1460) ExitProcess(1);
 ReleaseSRWLockExclusive(&lock);
 h[0]=CreateThread(0,0,worker,0,0,0); h[1]=CreateThread(0,0,worker,(void*)1,0,0);
 if(!h[0]||!h[1]||WaitForMultipleObjects(2,h,1,20000)!=0) ExitProcess(2);
 for(int i=0;i<2;i++) if(!GetExitCodeThread(h[i],&c)||c||!CloseHandle(h[i])) ExitProcess(3);
 if(count!=200||!WriteFile(GetStdHandle((D)-11),"WIN_SYNC PASS\n",14,&n,0)||n!=14) ExitProcess(4);
 ExitProcess(0);
}
