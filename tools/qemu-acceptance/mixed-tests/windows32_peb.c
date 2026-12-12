__declspec(dllimport) unsigned __stdcall FlsAlloc(void (__stdcall *)(void *));
__declspec(dllimport) int __stdcall FlsFree(unsigned);
__declspec(dllimport) int __stdcall FlsSetValue(unsigned,void *);
static volatile unsigned released;
static void __stdcall release_value(void *v){released+=(unsigned)v;}
__declspec(dllimport) int __stdcall TlsSetValue(unsigned,void *);
__declspec(dllimport) void * __stdcall TlsGetValue(unsigned);
__declspec(dllimport) unsigned __stdcall TlsAlloc(void);
__declspec(dllimport) int __stdcall TlsFree(unsigned);
__declspec(dllimport) unsigned short * __stdcall GetEnvironmentStringsW(void);
__declspec(dllimport) int __stdcall FreeEnvironmentStringsW(unsigned short *);
__declspec(dllimport) void __stdcall GetStartupInfoW(void *);
__declspec(dllimport) unsigned __stdcall GetCurrentDirectoryW(unsigned,unsigned short *);
__declspec(dllimport) void __stdcall ExitProcess(unsigned);
__declspec(dllimport) unsigned __stdcall GetLastError(void);
__declspec(dllimport) const unsigned short * __stdcall GetCommandLineW(void);
__declspec(dllimport) void __stdcall GetCurrentThreadStackLimits(unsigned *,unsigned *);
static unsigned fsread(unsigned o){unsigned v;__asm__ volatile("movl %%fs:(%1), %0":"=r"(v):"r"(o));return v;}
static unsigned read32(unsigned p){return *(volatile unsigned*)p;}
void mainCRTStartup(void){
 unsigned peb=fsread(0x30),teb=fsread(0x18),ldr=read32(peb+12),params=read32(peb+16),head=ldr+12,node=read32(head);
 if(!peb||!teb||!ldr||!params||node==head||read32(node+4)!=head||read32(node+24)!=read32(peb+8)) ExitProcess(1);
 if(!read32(params+0x44)||!read32(params+0x3c)||!fsread(0x2c)) ExitProcess(2);
 __asm__ volatile("movl $1234, %%fs:0x34":::"memory");
 if(GetLastError()!=1234) ExitProcess(3);
 __asm__ volatile("xor %%eax, %%eax; mov %%ax, %%fs":::"eax","memory");
 if(GetLastError()!=1234 || fsread(0x18)!=teb) ExitProcess(4);
 unsigned act=fsread(0x1a8);
 if(!act || read32(act)!=0 || read32(act+4)!=act+4 || read32(act+8)!=act+4) ExitProcess(5);
 if(read32(peb+4)!=0xffffffffu || !read32(peb+0x64)) ExitProcess(6);
 unsigned low=0,high=0;
 GetCurrentThreadStackLimits(&low,&high);
 if(low!=fsread(8)||high!=fsread(4)||high-low!=0x100000) ExitProcess(7);
 if((unsigned)GetCommandLineW()!=read32(params+0x44)||!GetCommandLineW()[0]) ExitProcess(8);
 unsigned short *env=GetEnvironmentStringsW();
 if((unsigned)env!=read32(params+0x48)||env[0]||env[1]||!FreeEnvironmentStringsW(env)) ExitProcess(9);
 unsigned info[17]; GetStartupInfoW(info); if(info[0]!=68||info[11]!=0x100||info[15]!=1||info[16]!=2) ExitProcess(10);
 unsigned short cwd[512]; unsigned n=GetCurrentDirectoryW(0,0); if(n<2||n>512||GetCurrentDirectoryW(512,cwd)!=n-1||cwd[n-1]) ExitProcess(11);
 if(fsread(0xf10)!=teb+0xf10||fsread(0xf14)!=teb+0xf10) ExitProcess(12);
 if(fsread(0xc4)!=0x409 || fsread(0xc8)!=0) ExitProcess(13);
 unsigned bitmap=read32(peb+0x40);
 if(!bitmap||read32(bitmap)!=64||read32(bitmap+4)!=peb+0x44) ExitProcess(14);
 unsigned slot=TlsAlloc();
 if(slot>=64||!(read32(peb+0x44+4*(slot/32))&(1u<<(slot%32)))) ExitProcess(15);
 if(!TlsFree(slot)||(read32(peb+0x44+4*(slot/32))&(1u<<(slot%32)))) ExitProcess(16);
 unsigned expansion=read32(peb+0x150), backing=fsread(0xf94);
 if(!expansion||!backing||read32(expansion)!=1024||read32(expansion+4)!=peb+0x154) ExitProcess(17);
 unsigned slots[1088];
 for(unsigned i=0;i<1088;i++){
   unsigned k=TlsAlloc(); slots[i]=k;
   if(k!=i) ExitProcess(18);
   unsigned bit=k<64?k:k-64, off=k<64?0x44:0x154;
   if(!(read32(peb+off+4*(bit/32))&(1u<<(bit%32)))) ExitProcess(19);
   if(!TlsSetValue(k,(void*)(k+1))||TlsGetValue(k)!=(void*)(k+1)) ExitProcess(20);
   if(read32(k<64?teb+0xe10+4*k:backing+4*(k-64))!=k+1) ExitProcess(21);
 }
 if(TlsAlloc()!=0xffffffffu) ExitProcess(22);
 for(unsigned i=1088;i>0;i--){
   unsigned k=slots[i-1],bit=k<64?k:k-64,off=k<64?0x44:0x154;
   if(!TlsFree(k)||(read32(peb+off+4*(bit/32))&(1u<<(bit%32)))) ExitProcess(23);
 }
 for(unsigned i=0;i<1088;i++){
   unsigned k=TlsAlloc(); if(k!=i||TlsGetValue(k)!=0) ExitProcess(24);
 }
 for(unsigned i=0;i<1088;i++) if(!TlsFree(i)) ExitProcess(25);
 if(fsread(0x6b4)!=fsread(0x20)||fsread(0x6b8)!=fsread(0x24)||fsread(0x1a4)!=0) ExitProcess(26);
 unsigned fls=FlsAlloc(release_value);
 if(fls==0xffffffffu||!FlsSetValue(fls,(void*)37)||!FlsFree(fls)||released!=37) ExitProcess(27);
 unsigned reused=FlsAlloc(0); if(reused!=fls||!FlsFree(reused)||released!=37) ExitProcess(28);
 if(read32(peb+0xa4)!=6||read32(peb+0xa8)!=1||(read32(peb+0xac)&65535)!=7601) ExitProcess(29);
 if(read32(params+4)!=0x90||!read32(params+0x74)||read32(params+0x68)!=0x100) ExitProcess(30);
 if(read32(peb+0xac)!=0x01001db1u || read32(peb+0x1f0)!=0x001e001cu) ExitProcess(31);
 const unsigned short *csd=(const unsigned short*)read32(peb+0x1f4);
 const char expected[]="Service Pack 1";
 for(unsigned i=0;i<sizeof(expected);i++) if(csd[i]!=(unsigned short)expected[i]) ExitProcess(32);
 if(fsread(0xf70)||fsread(0xf84)||fsread(0xfb0)) ExitProcess(33);
 ExitProcess(0);
}
