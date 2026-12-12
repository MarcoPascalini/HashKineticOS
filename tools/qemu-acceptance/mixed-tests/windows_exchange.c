__declspec(dllimport) unsigned long GetLogicalDrives(void);
__declspec(dllimport) int GetDiskFreeSpaceExA(const char *,unsigned long long *,unsigned long long *,unsigned long long *);
__declspec(dllimport) unsigned long GetFullPathNameA(const char *,unsigned long,char *,char **);
__declspec(dllimport) unsigned long GetModuleFileNameA(void *,char *,unsigned long);
__declspec(dllimport) unsigned long GetTempPathA(unsigned long,char *);
__declspec(dllimport) void *CreateFileA(const char *,unsigned long,unsigned long,void *,unsigned long,unsigned long,void *);
__declspec(dllimport) int WriteFile(void *,const void *,unsigned long,unsigned long *,void *);
__declspec(dllimport) int ReadFile(void *,void *,unsigned long,unsigned long *,void *);
__declspec(dllimport) int CloseHandle(void *);
__declspec(dllimport) unsigned long long GetTickCount64(void);
__declspec(dllimport) void ExitProcess(unsigned int);
__declspec(dllimport) unsigned long GetFileAttributesA(const char *);
__declspec(dllimport) int GetFileAttributesExA(const char *,int,void *);
__declspec(dllimport) int GetFileSizeEx(void *,long long *);
__declspec(dllimport) unsigned long GetLastError(void);
#define BAD ((void *)-1)
static const char req[]="HKOS-WIN-71";
static const char ack[]="HKOS-LINUX-71";
void mainCRTStartup(void){
 unsigned long long avail=0,total=0,free=0;
 if(!(GetLogicalDrives() & 4))ExitProcess(13);
 if(GetDiskFreeSpaceExA("C:\\",&avail,&total,&free) && (avail>free||free>total))ExitProcess(14);
 unsigned long n=0; char b[sizeof ack]; char path[260]; char *part=0;
 if(!GetFullPathNameA("C:\\home\\user\\test",260,path,&part)||!part||part[0]!='t')ExitProcess(9);
 if(!GetModuleFileNameA(0,path,260)||path[1]!=':')ExitProcess(10);
 if(!GetTempPathA(260,path)||path[1]!=':')ExitProcess(11);
 if(GetFullPathNameA("C:\\home",260,(char*)1,0)||GetLastError()!=998)ExitProcess(12);
 void *h=CreateFileA("C:\\home\\user\\hk71-request",0x40000000,3,0,1,128,0);
 if(h==BAD)ExitProcess(1);
 if(GetFileAttributesA(0)!=0xffffffffUL||GetLastError()!=87)ExitProcess(6);
 if(GetFileAttributesExA("C:\\home\\user\\hk71-request",1,b)||GetLastError()!=87)ExitProcess(7);
 if(GetFileSizeEx(h,0)||GetLastError()!=87)ExitProcess(8);
 if(!WriteFile(h,req,sizeof req,&n,0)||n!=sizeof req||!CloseHandle(h))ExitProcess(2);
 unsigned long long start=GetTickCount64(); volatile unsigned long v=1; int seen=0;
 while(GetTickCount64()-start<8000){
  for(unsigned i=0;i<10000;i++)v=v*33+1;
  if(!seen){h=CreateFileA("C:\\home\\user\\hk71-response",0x80000000,3,0,3,128,0);
   if(h!=BAD){int ok=ReadFile(h,b,sizeof b,&n,0); CloseHandle(h); if(ok&&n==sizeof b){seen=1;for(unsigned i=0;i<sizeof b;i++)if(b[i]!=ack[i])ExitProcess(3);}}}
  if(seen&&GetTickCount64()-start>=3000)ExitProcess(0);
 } ExitProcess(4);
}
