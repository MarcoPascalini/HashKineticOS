/* PE32 and PE32+ guest regression. No CRT or host-side device access. */
typedef unsigned long DWORD;
typedef void *HANDLE;
#ifdef _WIN64
typedef unsigned long long Word;
#else
typedef DWORD Word;
#endif
typedef struct { Word status, count; unsigned long long offset; HANDLE event; } Overlap;
#define API __declspec(dllimport)
API HANDLE __stdcall GetStdHandle(DWORD);
API int __stdcall WriteFile(HANDLE,const void*,DWORD,DWORD*,void*);
API HANDLE __stdcall CreateFileW(const unsigned short*,DWORD,DWORD,void*,DWORD,DWORD,HANDLE);
API int __stdcall ReadFile(HANDLE,void*,DWORD,DWORD*,Overlap*);
API int __stdcall CloseHandle(HANDLE);
API DWORD __stdcall GetLastError(void);
API void __stdcall Sleep(DWORD);
#ifdef _WIN64
typedef struct { void *base, *origin; DWORD initial, pad; Word size; DWORD state, protect, type, tail; } Basic;
typedef struct { DWORD begin,end,unwind; } RuntimeEntry;
API void* __stdcall RtlVirtualUnwind(DWORD,Word,Word,RuntimeEntry*,void*,Word*,Word*,Word*);
static __declspec(align(16)) Word context[154], locations[32], frame[12];
static unsigned char codes[]={
    9,12,8,0, 12,0x69,32,0,0,0, 8,0x78,1,0,
    6,0x34,1,0, 4,0x72, 0x70,0,0,0, 0,0,0,0
};
static unsigned char epilogue[]={
    9,7,3,0, 7,0x32, 3,0xc0, 1,0x30, 0,0, 0x70,0,0,0,
    0x48,0x83,0xc4,32,0x41,0x5c,0x5b,0xc3
};
extern int unwind_transfer(Word*);
extern int frame_search(void);
API DWORD __stdcall GetEnvironmentVariableW(const unsigned short*,unsigned short*,DWORD);
API unsigned short* __stdcall GetEnvironmentStringsW(void);
API int __stdcall FreeEnvironmentStringsW(unsigned short*);
static int environment_probe(void) {
    unsigned short mode[2]={0,0};
    if(GetEnvironmentVariableW(L"dotnet_enablewritexorexecute",0,0)!=2 ||
       GetEnvironmentVariableW(L"DOTNET_EnableWriteXorExecute",mode,2)!=1 ||
       mode[0]!='1' || mode[1]) return 211;
    unsigned short *block=GetEnvironmentStringsW(), *prev=0;
    if(!block) return 212;
    for(unsigned short *cur=block;*cur;){
        if(prev) {
            for(int j=0;;j++){
                int a=prev[j],b=cur[j];
                if(a>='a' && a<='z') a-=32;
                if(b>='a' && b<='z') b-=32;
                if(a=='=') a=0;
                if(b=='=') b=0;
                if(a>b) return 213;
                if(a<b || !a) break;
            }
        }
        prev=cur;
        while(*cur) cur++;
        cur++;
    }
    return prev && FreeEnvironmentStringsW(block) ? 0 : 214;
}
API void __stdcall RaiseException(DWORD,DWORD,DWORD,Word*);
HANDLE scope_handler;
static volatile int filter_result;
__declspec(noinline) static int c_scope_probe(void) {
    __try { RaiseException(0x12346,0,0,0); }
    __except(1) { filter_result=1; }
    if(filter_result!=1) return 203;
    __try { RaiseException(0x12347,0,0,0); }
    __except(filter_result) { filter_result=2; }
    if(filter_result!=2) return 204;
    __try {
        __try {
            __try { RaiseException(0x12348,0,0,0); }
            __except((filter_result=filter_result*10+3,0)) { return 206; }
        } __except((filter_result=filter_result*10+4,0)) { return 207; }
    } __except(filter_result==234) { filter_result=5; }
    if(filter_result!=5) return 208;
    __try { RaiseException(0x12349,0,0,0); filter_result=6; }
    __except(-1) { return 209; }
    return filter_result==6 ? 0 : 210;
}
static int epilogue_probe(void) {
    RuntimeEntry entry={0,24,0};
    Word base=(Word)epilogue, data=1, est=0;
    frame[4]=0x123456; frame[5]=0x234567; frame[6]=0x345678;
    context[0x98/8]=(Word)(frame+4);
    if (RtlVirtualUnwind(1,base,base+20,&entry,context,&data,&est,locations) || data ||
        context[0xd8/8]!=frame[4] || context[0x90/8]!=frame[5] ||
        context[0xf8/8]!=frame[6] || context[0x98/8]!=(Word)(frame+7) ||
        locations[28]!=(Word)(frame+4) || locations[19]!=(Word)(frame+5)) return 145;
    context[0x98/8]=(Word)(frame+5);
    context[0xd8/8]=19;
    if (RtlVirtualUnwind(1,base,base+22,&entry,context,&data,&est,locations) ||
        context[0xd8/8]!=19 || context[0xf8/8]!=frame[6]) return 146;
    context[0x98/8]=(Word)frame;
    if (RtlVirtualUnwind(1,base,base+16,&entry,context,&data,&est,locations) ||
        context[0xf8/8]!=frame[6]) return 147;
    epilogue[23]=0x90;
    context[0x98/8]=(Word)frame;
    if ((Word)RtlVirtualUnwind(1,base,base+16,&entry,context,&data,&est,locations)!=base+0x70 ||
        context[0xf8/8]!=frame[6]) return 148;
    return 0;
}
static int unwind_probe(void) {
    RuntimeEntry entry={0x100,0x200,0};
    Word base=(Word)codes, data=0, est=0;
    frame[1]=0x1234;
    frame[2]=0x7654; frame[3]=0x8765;
    frame[4]=0xabcdef; frame[5]=0xfedcba;
    frame[8]=0x12345678;
    context[0x98/8]=(Word)frame;
    if ((Word)RtlVirtualUnwind(1,base,base+0x120,&entry,context,&data,&est,locations)!=base+0x70 ||
        data!=base+24 || est!=(Word)frame) return 141;
    if (context[0x90/8]!=frame[1] || context[0x98/8]!=(Word)(frame+9) ||
        context[0xf8/8]!=frame[8] || locations[19]!=(Word)(frame+1)) return 142;
    if (context[0x200/8]!=frame[4] || context[0x208/8]!=frame[5] ||
        context[0x210/8]!=frame[2] || context[0x218/8]!=frame[3] ||
        locations[6]!=(Word)(frame+4) || locations[7]!=(Word)(frame+2)) return 143;
    context[0x98/8]=(Word)frame;
    context[0x200/8]=77; locations[6]=11;
    if (RtlVirtualUnwind(1,base,base+0x108,&entry,context,&data,&est,locations) ||
        context[0x200/8]!=77 || locations[6]!=11 || data) return 144;
    return 0;
}
API DWORD __stdcall RegCreateKeyExA(HANDLE,const char*,DWORD,char*,DWORD,DWORD,void*,HANDLE*,DWORD*);
API DWORD __stdcall RegSetValueExA(HANDLE,const char*,DWORD,DWORD,const void*,DWORD);
API DWORD __stdcall RegQueryValueExA(HANDLE,const char*,DWORD*,DWORD*,void*,DWORD*);
API DWORD __stdcall RegGetValueA(HANDLE,const char*,const char*,DWORD,DWORD*,void*,DWORD*);
API DWORD __stdcall RegGetValueW(HANDLE,const unsigned short*,const unsigned short*,DWORD,DWORD*,void*,DWORD*);
API DWORD __stdcall RegFlushKey(HANDLE);
API DWORD __stdcall RegCloseKey(HANDLE);
API DWORD __stdcall RegDeleteKeyExA(HANDLE,const char*,DWORD,DWORD);
API int __stdcall GetHandleInformation(HANDLE,DWORD*);
API int __stdcall SetHandleInformation(HANDLE,DWORD,DWORD);
API HANDLE __stdcall CreateEventW(void*,int,int,const unsigned short*);
API HANDLE __stdcall CreateEventA(void*,int,int,const char*);
API HANDLE __stdcall CreateSemaphoreA(void*,long,long,const char*);
API HANDLE __stdcall CreateMutexA(void*,int,const char*);
API DWORD __stdcall SignalObjectAndWait(HANDLE,HANDLE,DWORD,int);
API DWORD __stdcall WaitForSingleObject(HANDLE,DWORD);
API DWORD __stdcall ResumeThread(HANDLE);
API DWORD __stdcall SuspendThread(HANDLE);
static DWORD __stdcall suspended_probe(void *arg) {
    *(volatile DWORD*)arg=42;
    return 0;
}
API HANDLE __stdcall CreateThread(void*,Word,DWORD (__stdcall *)(void*),void*,DWORD,DWORD*);
typedef int (__stdcall *WaitAddr)(volatile void*,void*,Word,DWORD);
static void (__stdcall *wakeOne)(void*);
static DWORD __stdcall wake_worker(void *arg) {
    Sleep(100);
    wakeOne(arg);
    return 0;
}
API HANDLE __stdcall CreateNamedPipeA(const char*,DWORD,DWORD,DWORD,DWORD,DWORD,DWORD,void*);
API int __stdcall ConnectNamedPipe(HANDLE,Overlap*);
API int __stdcall CancelIoEx(HANDLE,Overlap*);
API int __stdcall CancelIo(HANDLE);
API HANDLE __stdcall CreateIoCompletionPort(HANDLE,HANDLE,Word,DWORD);
API int __stdcall DuplicateHandle(HANDLE,HANDLE,HANDLE,HANDLE*,DWORD,int,DWORD);
API HANDLE __stdcall GetCurrentThread(void);
API DWORD __stdcall GetCurrentThreadId(void);
API DWORD __stdcall GetThreadId(HANDLE);
API int __stdcall GetExitCodeThread(HANDLE,DWORD*);
static DWORD __stdcall duplicate_self(void *out) {
    return DuplicateHandle((HANDLE)-1,GetCurrentThread(),(HANDLE)-1,(HANDLE*)out,0,0,2) ? 42 : 1;
}
API int __stdcall PostQueuedCompletionStatus(HANDLE,DWORD,Word,Overlap*);
API int __stdcall GetQueuedCompletionStatus(HANDLE,DWORD*,Word*,Overlap**,DWORD);
API HANDLE __stdcall LoadLibraryA(const char*);
API void* __stdcall GetProcAddress(HANDLE,const char*);
typedef int (*WideInt)(int,unsigned short*,Word,int);
typedef int (*NarrowCopy)(char*,Word,const char*,Word);
typedef int (*WideCopy)(unsigned short*,Word,const unsigned short*);
API int __stdcall IsEqualGUID(const void*,const void*);
API DWORD __stdcall NtQueryVirtualMemory(HANDLE,const volatile void*,DWORD,Basic*,Word,Word*);
API DWORD __stdcall NtMapViewOfSection(HANDLE,HANDLE,void**,Word,Word,Word*,Word*,DWORD,DWORD,DWORD);
API DWORD __stdcall NtUnmapViewOfSection(HANDLE,const volatile void*);
API void* __stdcall VirtualAllocEx(HANDLE,void*,Word,DWORD,DWORD);
API int __stdcall VirtualProtectEx(HANDLE,void*,Word,DWORD,DWORD*);
API int __stdcall VirtualFreeEx(HANDLE,void*,Word,DWORD);
API Word __stdcall VirtualQuery(const volatile void*,Basic*,Word);
API Word __stdcall VirtualQueryEx(HANDLE,const volatile void*,Basic*,Word);
API HANDLE __stdcall OpenFileMappingA(DWORD,int,const char*);
API int __stdcall VirtualProtect(void*,Word,DWORD,DWORD*);
API HANDLE __stdcall CreateFileMappingW(HANDLE,void*,DWORD,DWORD,DWORD,const unsigned short*);
API void* __stdcall MapViewOfFile(HANDLE,DWORD,DWORD,DWORD,Word);
API int __stdcall UnmapViewOfFile(const volatile void*);
API int __stdcall VirtualLock(void*,Word);
API int __stdcall VirtualUnlock(void*,Word);
API void* __stdcall VirtualAlloc(void*,Word,DWORD,DWORD);
API int __stdcall VirtualFree(void*,Word,DWORD);
#endif
#define REPORT(s) WriteFile(GetStdHandle((DWORD)-11),s,sizeof(s)-1,&n,0)
int mainCRTStartup(void) {
    DWORD n;
#ifdef _WIN64
    HANDLE root=(HANDLE)0xffffffff80000001ULL, reg=0;
    DWORD disposition=0, value=0x456789ab, regType=0, regSize=4;
    const char *path="Software\\HKOSProbe35\\Child";
    if (RegCreateKeyExA(root,path,0,0,0,0x2001f,0,&reg,&disposition)) return 171;
    if (disposition==1) {
        if (RegSetValueExA(reg,"Number",0,4,&value,4)) return 172;
        if (RegSetValueExA(reg,"Number",0,4,0,4)!=87 ||
            RegSetValueExA(reg,"Number",0,3,&value,65537)!=87) return 173;
        if (RegSetValueExA(reg,"List",0,7,"a\0b\0",4)) return 178;
        if (RegFlushKey(reg) || RegCloseKey(reg)) return 174;
        REPORT("HKOS_REG_WRITE_OK\r\n");
        return 0;
    }
    value=0;
    if (disposition!=2 || RegQueryValueExA(reg,"NUMBER",0,&regType,&value,&regSize) ||
        regType!=4 || regSize!=4 || value!=0x456789ab) return 175;
    char list[6];
    regSize=sizeof list;
    if (RegGetValueA(root,path,"list",32,&regType,list,&regSize) || regType!=7 ||
        regSize!=5 || list[0]!='a' || list[1] || list[2]!='b' || list[3] || list[4]) return 179;
    if (RegGetValueW(reg,0,L"List",32,0,0,&regSize) || regSize!=10) return 180;
    regSize=4;
    if (RegGetValueA(reg,0,"Number",0x20000002,0,&value,&regSize)!=1630 || value) return 181;
    regSize=2; value=0xffffffff;
    if (RegGetValueA(reg,0,"Number",0x20000010,0,&value,&regSize)!=234 ||
        regSize!=4 || value!=0xffff0000) return 182;
    REPORT("HKOS_REG_TYPES_OK\r\n");
    if (RegDeleteKeyExA(root,"Software\\HKOSProbe35",0,0)!=5) return 176;
    if (RegCloseKey(reg) || RegDeleteKeyExA(root,path,0,0) ||
        RegDeleteKeyExA(root,"Software\\HKOSProbe35",0,0)) return 177;
    REPORT("HKOS_REG_RELOAD_OK\r\n");
#ifdef HKOS_REG_BOOT
    return 0;
#endif
    HANDLE ole=LoadLibraryA("oleaut32.dll"), controls=LoadLibraryA("comctl32.dll");
    typedef unsigned short* (*AllocBstr)(const unsigned short*,DWORD);
    typedef DWORD (*BstrLen)(const unsigned short*);
    typedef void (*FreeBstr)(unsigned short*);
    AllocBstr allocBstr=(AllocBstr)GetProcAddress(ole,(const char*)4);
    BstrLen length=(BstrLen)GetProcAddress(ole,(const char*)7);
    FreeBstr freeBstr=(FreeBstr)GetProcAddress(ole,(const char*)6);
    if (!allocBstr || !length || !freeBstr || (void*)length!=GetProcAddress(ole,"SysStringLen")) return 161;
    unsigned short *bstr=allocBstr(L"A\0Z",3);
    if (!bstr || length(bstr)!=3 || bstr[2]!='Z') return 162;
    freeBstr(bstr);
    if (GetProcAddress(ole,(const char*)0xffff) || GetLastError()!=127) return 163;
    void *subclass=GetProcAddress(controls,(const char*)410);
    if (!subclass || subclass!=GetProcAddress(controls,"SetWindowSubclass")) return 164;
    REPORT("HKOS_ORDINAL_OK\r\n");
    HANDLE nine=LoadLibraryA("d3d9.dll"), eleven=LoadLibraryA("d3d11.dll"), twelve=LoadLibraryA("d3d12.dll");
    if (!nine || !eleven || !twelve || nine==eleven || eleven==twelve || nine==twelve) return 165;
    if (GetProcAddress(nine,"D3D12CreateDevice") || GetProcAddress(twelve,"Direct3DCreate9") ||
        !GetProcAddress(eleven,"D3D11CreateDevice")) return 166;
    typedef DWORD (*Make9)(DWORD,void**);
    typedef DWORD (*Make12)(void*,DWORD,const void*,void**);
    Make9 make9=(Make9)GetProcAddress(nine,"Direct3DCreate9Ex");
    Make12 make12=(Make12)GetProcAddress(twelve,"D3D12CreateDevice");
    void *device=(void*)1;
    if (!make9 || make9(32,&device)!=0x8876086aUL || device) return 167;
    device=(void*)1;
    if (!make12 || make12(0,0xb000,0,&device)!=0x887a0004UL || device) return 168;
    REPORT("HKOS_D3D_MODULES_OK\r\n");
    int envrc=environment_probe(); if(envrc) return envrc;
    REPORT("HKOS_WIN_ENV_OK\r\n");
    if(frame_search()!=2) return 202;
    REPORT("HKOS_FRAME_SEARCH_OK\r\n");
    scope_handler=(HANDLE)GetProcAddress(LoadLibraryA("msvcrt.dll"),"__C_specific_handler");
    if(!scope_handler) return 205;
    int scope=c_scope_probe(); if(scope) return scope;
    REPORT("HKOS_FILTER_CHAIN_OK\r\n");
    REPORT("HKOS_C_SCOPE_OK\r\n");
    int transfer=unwind_transfer(0);
    if (transfer) return transfer;
    transfer=unwind_transfer(context);
    if (transfer || context[0x78/8]!=0x5678 || context[0x90/8]!=0x1234) return 153;
    REPORT("HKOS_UNWIND_TRANSFER_OK\r\n");
    int epilogueCode=epilogue_probe();
    if (epilogueCode) return epilogueCode;
    REPORT("HKOS_EPILOGUE_OK\r\n");
    int unwindCode=unwind_probe();
    if (unwindCode) return unwindCode;
    REPORT("HKOS_X64_UNWIND_OK\r\n");
    {
        struct { DWORD size; void *descriptor; int inherit; } sa={24,0,1};
        HANDLE h=CreateEventW(&sa,1,1,0),dup=0;
        DWORD flags=0;
        if(!h || !GetHandleInformation(h,&flags) || flags!=1) return 239;
        if(!SetHandleInformation(h,2,2) || CloseHandle(h) ||
           !GetHandleInformation(h,&flags) || flags!=3) return 240;
        if(!DuplicateHandle((HANDLE)-1,h,(HANDLE)-1,&dup,0,1,2) ||
           !GetHandleInformation(dup,&flags) || flags!=1) return 241;
        if(!SetHandleInformation(h,3,0) || !CloseHandle(h) || GetHandleInformation(h,&flags) ||
           WaitForSingleObject(dup,0) || !CloseHandle(dup)) return 242;
        sa.size=1;
        if(CreateEventW(&sa,1,1,0) || GetLastError()!=87) return 243;
        REPORT("HKOS_EVENT_FLAGS_OK\r\n");
    }
    HANDLE event=CreateEventA(0,0,0,0), gate=CreateEventA(0,0,0,0);
    HANDLE sem=CreateSemaphoreA(0,0,1,0), mutex=CreateMutexA(0,1,0);
    if (!event || !gate || !sem || !mutex) return 130;
    if (SignalObjectAndWait(event,gate,0,0)!=258 || WaitForSingleObject(event,0) ||
        WaitForSingleObject(event,0)!=258) return 131;
    if (SignalObjectAndWait(sem,gate,0,0)!=258 ||
        SignalObjectAndWait(sem,gate,0,0)!=0xffffffffUL || GetLastError()!=298) return 132;
    if (SignalObjectAndWait(mutex,sem,0,0) || WaitForSingleObject(sem,0)!=258) return 133;
    if (SignalObjectAndWait(mutex,gate,0,0)!=0xffffffffUL || GetLastError()!=288) return 134;
    if (!CloseHandle(event)||!CloseHandle(gate)||!CloseHandle(sem)||!CloseHandle(mutex)) return 135;
    REPORT("HKOS_SIGNAL_WAIT_OK\r\n");
    HANDLE kernel=LoadLibraryA("kernel32.dll");
    WaitAddr waitAddr=(WaitAddr)GetProcAddress(kernel,"WaitOnAddress");
    wakeOne=(void (__stdcall *)(void*))GetProcAddress(kernel,"WakeByAddressSingle");
    Word watched=0, compare=1ULL<<48;
    if (!waitAddr || !wakeOne || !waitAddr(&watched,&compare,8,0)) return 136;
    if (waitAddr(&watched,&compare,4,0) || GetLastError()!=1460) return 137;
    if (waitAddr(&watched,&compare,2,20) || GetLastError()!=1460) return 138;
    {
        volatile DWORD ran=0;
        DWORD tid=0;
        HANDLE t=CreateThread(0,0,suspended_probe,(void*)&ran,4,&tid);
        if(!t || !tid || WaitForSingleObject(t,10)!=258 || ran) return 244;
        if(SuspendThread(t)!=1 || ResumeThread(t)!=2 || WaitForSingleObject(t,10)!=258 || ran) return 245;
        if(ResumeThread(t)!=1 || WaitForSingleObject(t,5000) || ran!=42) return 246;
        if(!CloseHandle(t) || ResumeThread(t)!=0xffffffffUL || GetLastError()!=6) return 247;
        REPORT("HKOS_SUSPENDED_START_OK\r\n");
    }
    {
        HANDLE primary=0,alias=0;
        DWORD id=0,code=0,flags=0;
        if(!DuplicateHandle((HANDLE)-1,GetCurrentThread(),(HANDLE)-1,&primary,0,1,2) ||
           primary==GetCurrentThread() || GetThreadId(primary)!=GetCurrentThreadId() ||
           !GetHandleInformation(primary,&flags) || flags!=1 ||
           WaitForSingleObject(primary,0)!=258 || !GetExitCodeThread(primary,&code) || code!=259) return 248;
        HANDLE t=CreateThread(0,0,duplicate_self,&alias,0,&id);
        if(!t || WaitForSingleObject(t,5000) || !CloseHandle(t) || !alias) return 249;
        if(GetThreadId(alias)!=id || WaitForSingleObject(alias,0) ||
           !GetExitCodeThread(alias,&code) || code!=42 || !CloseHandle(alias)) return 250;
        if(WaitForSingleObject(primary,0)!=258 || !CloseHandle(primary)) return 251;
        REPORT("HKOS_THREAD_ALIAS_OK\r\n");
    }
    HANDLE worker=CreateThread(0,0,wake_worker,&watched,0,0);
    if (!worker || !waitAddr(&watched,&compare,1,3000) || WaitForSingleObject(worker,3000) ||
        !CloseHandle(worker)) return 139;
    REPORT("HKOS_ADDRESS_WAKE_OK\r\n");
    DWORD left[4]={1,2,3,4}, right[4]={1,2,3,4};
    if (!IsEqualGUID(left,right)) return 87;
    right[3]=5;
    if (IsEqualGUID(left,right)) return 88;
    REPORT("HKOS_GUID_OK\r\n");
    HANDLE crt=LoadLibraryA("msvcrt.dll");
    {
        typedef struct { char *message; unsigned char owned; } ExceptionData;
        typedef void (*CopyException)(ExceptionData*,ExceptionData*);
        typedef void (*DestroyException)(ExceptionData*);
        typedef HANDLE *(*ExceptionSlot)(void);
        CopyException copyEx=(CopyException)GetProcAddress(crt,"__std_exception_copy");
        DestroyException destroyEx=(DestroyException)GetProcAddress(crt,"__std_exception_destroy");
        ExceptionSlot record=(ExceptionSlot)GetProcAddress(crt,"__current_exception");
        ExceptionSlot context=(ExceptionSlot)GetProcAddress(crt,"__current_exception_context");
        if(!copyEx || !destroyEx || !record || !context) return 196;
        char msg[]="test";
        ExceptionData source={msg,1}, dest={0,0};
        copyEx(&source,&dest);
        msg[0]='X';
        if(!dest.owned || !dest.message || dest.message==msg || dest.message[0]!='t' || dest.message[4]) return 197;
        destroyEx(&dest);
        if(dest.message || dest.owned) return 198;
        source.owned=0;
        copyEx(&source,&dest);
        if(dest.message!=msg || dest.owned) return 199;
        destroyEx(&dest);
        HANDLE *r=record(), *c=context();
        if(!r || !c || r==c || *r || *c) return 200;
        *r=crt;
        if(*record()!=crt || *context()) return 201;
        *r=0;
        REPORT("HKOS_CRT_EXCEPTION_OK\r\n");
    }
    if (!crt) return 89;
    WideInt convert=(WideInt)GetProcAddress(crt,"_itow_s");
    NarrowCopy copy=(NarrowCopy)GetProcAddress(crt,"strncpy_s");
    WideCopy cat=(WideCopy)GetProcAddress(crt,"wcscat_s");
    if (!convert || !copy || !cat) return 90;
    unsigned short buf[12];
    char dst[5];
    if (convert(-31,buf,12,10) || buf[0]!='-' || buf[1]!='3' || buf[2]!='1' || buf[3]) return 91;
    if (cat(buf,12,L"xy") || buf[3]!='x' || buf[4]!='y' || buf[5]) return 92;
    if (convert(35,buf,12,36) || buf[0]!='z' || buf[1]) return 93;
    if (convert(35,buf,2,10)!=34 || buf[0]) return 94;
    if (copy(dst,5,"abcdef",3) || dst[0]!='a' || dst[2]!='c' || dst[3]) return 95;
    if (copy(dst,5,"abcdef",(Word)-1)!=80 || dst[3]!='d' || dst[4]) return 96;
    if (copy(dst,5,"abcdef",5)!=34 || dst[0]) return 97;
    REPORT("HKOS_CRT_BUFFER_OK\r\n");
    Basic info;
    typedef int (*DescriptorCall)(int);
    DescriptorCall duplicateFd=(DescriptorCall)GetProcAddress(crt,"_dup");
    DescriptorCall closeFd=(DescriptorCall)GetProcAddress(crt,"_close");
    if (!duplicateFd || !closeFd || duplicateFd(-1)!=-1) return 98;
    int fdCopy=duplicateFd(1);
    if (fdCopy<3 || closeFd(fdCopy) || closeFd(fdCopy)!=-1) return 99;
    REPORT("HKOS_CRT_DUP_OK\r\n");
    HANDLE self=(HANDLE)-1;
    if (VirtualAllocEx(0,0,4096,0x3000,4) || GetLastError()!=6) return 80;
    char *local=VirtualAllocEx(self,0,4096,0x3000,1);
    if (!local || !VirtualProtectEx(self,local,4096,4,&n) || n!=1) return 81;
    local[0]=29;
    Word returned=(Word)-1;
    if (NtQueryVirtualMemory(self,local,0,&info,47,&returned)!=0xc0000004UL || returned!=48) return 82;
    returned=(Word)-1;
    if (NtQueryVirtualMemory(self,local,0,&info,sizeof info,&returned) || returned!=48 ||
        info.initial!=1 || info.protect!=4 || info.origin!=local) return 83;
    if (VirtualFreeEx(0,local,0,0x8000) || local[0]!=29 || !VirtualFreeEx(self,local,0,0x8000)) return 84;
    if (VirtualAlloc(local,4096,0x1000,4) || GetLastError()!=487) return 85;
    REPORT("HKOS_VM_EX_OK\r\n");
    char *r=VirtualAlloc(0,12288,0x2000,4);
    if (!r || VirtualQuery(r+1,&info,sizeof info)!=48 || info.state!=0x2000 ||
        info.size!=12288 || info.protect || info.initial!=4 || info.origin!=r) return 71;
    if (VirtualProtect(r,4096,4,&n)) return 72;
    if (VirtualAlloc(r+4097,1,0x1000,4)!=r+4096) return 73;
    if (VirtualProtect(r+4096,8192,2,&n)) return 74;
    r[4096]=42;
    if (!VirtualProtect(r+4096,4096,1,&n) || n!=4) return 75;
    if (VirtualQueryEx((HANDLE)-1,r+4097,&info,sizeof info)!=48 ||
        info.base!=r+4096 || info.origin!=r || info.initial!=4 || info.protect!=1 ||
        info.size!=4096 || info.type!=0x20000 || info.state!=0x1000) return 76;
    if (VirtualQuery(r+8192,&info,sizeof info)!=48 || info.state!=0x2000 || info.origin!=r) return 77;
    if (!VirtualFree(r+4096,4096,0x4000) || VirtualQuery(r,&info,sizeof info)!=48 ||
        info.state!=0x2000 || info.size!=12288) return 78;
    if (!VirtualFree(r,0,0x8000) || VirtualQuery(r,&info,sizeof info)!=48 ||
        info.origin || info.state!=0x10000) return 79;
    {
        const Word span=1ULL<<38;
        volatile unsigned char *region=VirtualAlloc(0,span,0x2000,4);
        if(!region || ((Word)region & 65535) ||
           VirtualQuery(region,&info,sizeof info)!=48 || info.size!=span || info.state!=0x2000) return 252;
        void *endPage=(void*)(region+span-4096);
        if(VirtualAlloc((void*)region,4096,0x1000,4)!=region ||
           VirtualAlloc(endPage,4096,0x1000,4)!=endPage) return 253;
        region[0]=11; region[span-1]=22;
        if(region[0]!=11 || region[span-1]!=22 ||
           VirtualQuery(region+4096,&info,sizeof info)!=48 || info.state!=0x2000 ||
           info.size!=span-8192 || !VirtualFree((void*)region,0,0x8000)) return 254;
        REPORT("HKOS_SPARSE_RESERVE_OK\r\n");
    }
    REPORT("HKOS_VM_QUERY_OK\r\n");
    volatile unsigned char *mem=VirtualAlloc(0,12288,0x3000,4);
    if (!mem) return 61;
    mem[0]=31; mem[4096]=42; mem[8192]=53;
    if (!VirtualProtect((void*)mem,4096,1,&n) || n!=4) return 62;
    if (!VirtualProtect((void*)mem,4096,4,&n) || n!=1 || mem[0]!=31) return 63;
    if (!VirtualFree((void*)(mem+4097),1,0x4000)) return 64;
    if (VirtualAlloc((void*)(mem+4096),4096,0x1000,4)!=mem+4096) return 65;
    if (mem[0]!=31 || mem[4096]!=0 || mem[8192]!=53) return 66;
    if (VirtualFree((void*)(mem+8192),4097,0x4000) || mem[8192]!=53) return 67;
    if (!VirtualFree((void*)mem,0,0x4000)) return 68;
    if (VirtualAlloc((void*)mem,12288,0x1000,4)!=mem || mem[0] || mem[8192]) return 69;
    if (!VirtualFree((void*)mem,0,0x8000)) return 70;
    REPORT("HKOS_DECOMMIT_OK\r\n");
    HANDLE named=CreateFileMappingW((HANDLE)-1,0,4,0,4096,L"HKOSNamed");
    if (!named) return 51;
    HANDLE duplicate=CreateFileMappingW((HANDLE)-1,0,4,0,8192,L"HKOSNamed");
    if (!duplicate || GetLastError()!=183 || duplicate==named) return 52;
    volatile char *writer=MapViewOfFile(duplicate,2,0,0,4096);
    if (!writer || !CloseHandle(named) || !CloseHandle(duplicate)) return 53;
    writer[7]=85;
    HANDLE reader=OpenFileMappingA(4,0,"HKOSNamed");
    if (!reader || MapViewOfFile(reader,2,0,0,4096) || GetLastError()!=5) return 54;
    volatile char *view=MapViewOfFile(reader,4,0,0,4096);
    if (!view || view[7]!=85 || VirtualProtect((void*)view,4096,4,&n)) return 55;
    if (VirtualFree((void*)view,0,0x8000) || view[7]!=85 ||
        VirtualQuery(view,&info,sizeof info)!=48 || info.initial!=2 || info.type!=0x40000) return 86;
    if (!CloseHandle(reader) || !UnmapViewOfFile(writer) || !UnmapViewOfFile(view)) return 56;
    if (OpenFileMappingA(4,0,"HKOSNamed") || GetLastError()!=2) return 57;
    REPORT("HKOS_MAPPING_LIFETIME_OK\r\n");
    {
        HANDLE jit=CreateFileMappingW((HANDLE)-1,0,0x04000040,0,65536,0);
        if(!jit) return 232;
        void *reservation=MapViewOfFile(jit,0x26,0,0,4096);
        if(!reservation || VirtualQuery(reservation,&info,sizeof info)!=48 || info.state!=0x2000 ||
           VirtualAlloc(reservation,4096,0x1000,0x40) ||
           VirtualAlloc(reservation,4096,0x1000,4)!=reservation ||
           VirtualQuery(reservation,&info,sizeof info)!=48 || info.protect!=4 ||
           !VirtualProtect(reservation,4096,0x20,&n) || n!=4 ||
           VirtualProtect(reservation,4096,0x40,&n) || !UnmapViewOfFile(reservation)) return 238;
        void *rx=MapViewOfFile(jit,0x24,0,0,4096);
        if(!rx || VirtualAlloc(rx,4096,0x1000,0x20)!=rx) return 233;
        unsigned char *rw=MapViewOfFile(jit,2,0,0,4096);
        if(!rw || rw==rx || !CloseHandle(jit)) return 234;
        if(VirtualProtect(rx,4096,4,&n) || VirtualProtect(rw,4096,0x20,&n) ||
           VirtualProtect(rx,4096,0x40,&n)) return 235;
        if(VirtualQuery(rx,&info,sizeof info)!=48 || info.protect!=0x20 ||
           VirtualQuery(rw,&info,sizeof info)!=48 || info.protect!=4) return 236;
        /* Minimal x64 JIT function returning the integer 42. */
        rw[0]=0xb8; rw[1]=42; rw[2]=rw[3]=rw[4]=0; rw[5]=0xc3;
        if(!UnmapViewOfFile(rw) || ((int (*)(void))rx)()!=42 || !UnmapViewOfFile(rx)) return 237;
        REPORT("HKOS_JIT_VIEWS_OK\r\n");
    }
    {
        HANDLE reserved=CreateFileMappingW((HANDLE)-1,0,0x04000004,0,131072,0);
        if(!reserved) return 225;
        volatile char *all=MapViewOfFile(reserved,2,0,0,0);
        volatile char *part=MapViewOfFile(reserved,4,0,65536,0);
        if(!all || !part || VirtualQuery(part,&info,sizeof info)!=48 || info.state!=0x2000) return 226;
        if(VirtualProtect((void*)part,4096,2,&n) || VirtualAlloc((void*)part,4096,0x1000,4)) return 227;
        if(VirtualAlloc((void*)(all+65536),4096,0x1000,4)!=all+65536) return 228;
        if(VirtualQuery(part,&info,sizeof info)!=48 || info.state!=0x1000 || info.protect!=2 ||
           VirtualQuery(part+4096,&info,sizeof info)!=48 || info.state!=0x2000) return 229;
        all[65536]=72;
        if(part[0]!=72 || !UnmapViewOfFile(part) || !UnmapViewOfFile(all)) return 230;
        part=MapViewOfFile(reserved,4,0,65536,0);
        if(!part || !CloseHandle(reserved) || part[0]!=72 || !UnmapViewOfFile(part)) return 231;
        REPORT("HKOS_RESERVED_SECTION_OK\r\n");
    }
    {
        const DWORD span=65*1024*1024;
        HANDLE large=CreateFileMappingW((HANDLE)-1,0,0x08000004,0,span,0);
        if(!large) return 215;
        volatile char *whole=MapViewOfFile(large,2,0,0,0);
        volatile char *tail=MapViewOfFile(large,4,0,span-65536,65536);
        if(!whole || !tail || !CloseHandle(large)) return 216;
        if(whole[0] || tail[65535]) return 217;
        whole[span-1]=91;
        if(tail[65535]!=91 || !UnmapViewOfFile(whole) || tail[65535]!=91 ||
            !UnmapViewOfFile(tail)) return 218;
        REPORT("HKOS_LARGE_VIEW_OK\r\n");
    }
    HANDLE section=CreateFileMappingW((HANDLE)-1,0,4,0,131072,0);
    if (!section) return 41;
    {
        void *base=(void*)0x30000000000ULL;
        Word *size=VirtualAlloc(0,4096,0x3000,4);
        if(!size) return 219;
        *size=123;
        if(!VirtualProtect(size,4096,2,&n)) return 220;
        if(NtMapViewOfSection(section,self,&base,0,0,0,size,2,0,4)!=0xc0000005UL ||
           base!=(void*)0x30000000000ULL || *size!=123) return 221;
        if(!VirtualProtect(size,4096,4,&n)) return 222;
        if(NtMapViewOfSection(section,self,&base,0,0,0,size,2,0,4) ||
           base!=(void*)0x30000000000ULL || *size!=4096) return 223;
        if(NtUnmapViewOfSection(self,base) || !VirtualFree(size,0,0x8000)) return 224;
        REPORT("HKOS_NT_VIEW_OUTPUT_OK\r\n");
    }
    volatile char *first=MapViewOfFile(section,2,0,0,131072);
    volatile char *second=MapViewOfFile(section,2,0,65536,4096);
    if (!first || !second || first==second) return 42;
    first[0]=1;
    first[65536]=42;
    if (second[0]!=42) return 43;
    second[1]=65;
    if (first[65537]!=65 || first[0]!=1) return 44;
    if (NtUnmapViewOfSection(self,first+65537) || second[0]!=42 ||
        NtUnmapViewOfSection(self,first)!=0xc0000019UL || !UnmapViewOfFile(second)) return 45;
    REPORT("HKOS_NT_VIEW_OK\r\n");
    volatile char *last=MapViewOfFile(section,4,0,0,131072);
    if (!last || !CloseHandle(section)) return 46;
    if (last[0]!=1 || last[65536]!=42 || last[65537]!=65) return 47;
    if (!UnmapViewOfFile(last) || UnmapViewOfFile(last)) return 48;
    REPORT("HKOS_SECTION_ALIAS_OK\r\n");
    char *region=VirtualAlloc(0,8192,0x3000,4);
    if (!region || !VirtualLock(region+4095,2)) return 31;
    if (!VirtualUnlock(region,4096)) return 32;
    if (VirtualUnlock(region,8192) || GetLastError()!=158) return 33;
    if (!VirtualUnlock(region+4096,4096)) return 34;
    if (!VirtualFree(region,0,0x8000)) return 35;
    if (VirtualLock(region,1)) return 36;
    REPORT("HKOS_WIN_LOCK_OK\r\n");
#endif
    char data[10];
    Overlap ov = {0};
    HANDLE scratch = CreateFileW(L"C:\\home\\user\\hk-io-test.tmp",0xc0000000,0,0,2,0,0);
    if (scratch == (HANDLE)-1) return 21;
    if (!WriteFile(scratch,"ABCDE",5,&n,0) || n!=5) return 22;
    ov.offset=2;
    if (!WriteFile(scratch,"xy",2,&n,&ov) || n!=2 || ov.count!=2) return 23;
    if (!WriteFile(scratch,"F",1,&n,0) || n!=1) return 24;
#ifdef _WIN64
    HANDLE lockedAlias=0;
    if (!DuplicateHandle(self,scratch,self,&lockedAlias,0,0,2)) return 121;
#endif
    if (!CloseHandle(scratch)) return 25;
#ifdef _WIN64
    HANDLE denied=CreateFileW(L"C:\\home\\user\\hk-io-test.tmp",0x80000000,1,0,3,0,0);
    if (denied!=(HANDLE)-1 || GetLastError()!=32 || !CloseHandle(lockedAlias)) return 122;
    REPORT("HKOS_SHARE_ALIAS_OK\r\n");
#endif
    scratch=CreateFileW(L"C:\\home\\user\\hk-io-test.tmp",0x80000000,1,0,3,0,0);
#ifdef _WIN64
    if(CreateFileMappingW(scratch,0,0x20,0,0,0) || GetLastError()!=5) return 180;
#endif
    if (!ReadFile(scratch,data,6,&n,0) || n!=6) return 26;
    for (int j=0;j<6;j++) if(data[j]!="ABxyEF"[j]) return 27;
    if (!CloseHandle(scratch)) return 28;
#ifdef _WIN64
    {
        typedef HANDLE (*OpenStream)(const char*,const char*);
        typedef int (*PosStream)(HANDLE,long long*);
        typedef int (*StreamOp)(HANDLE);
        OpenStream openStream=(OpenStream)GetProcAddress(crt,"fopen");
        PosStream save=(PosStream)GetProcAddress(crt,"fgetpos");
        PosStream restore=(PosStream)GetProcAddress(crt,"fsetpos");
        StreamOp nextByte=(StreamOp)GetProcAddress(crt,"fgetc");
        StreamOp atEnd=(StreamOp)GetProcAddress(crt,"feof");
        StreamOp closeStream=(StreamOp)GetProcAddress(crt,"fclose");
        if (!openStream || !save || !restore || !nextByte || !atEnd || !closeStream) return 190;
        HANDLE stream=openStream("C:\\home\\user\\hk-io-test.tmp","rb");
        long long pos=-1;
        if (!stream || nextByte(stream)!='A' || save(stream,&pos) || pos!=1) return 191;
        for(int j=1;j<6;j++) if(nextByte(stream)!="ABxyEF"[j]) return 192;
        if(nextByte(stream)!=-1 || !atEnd(stream)) return 193;
        if(restore(stream,&pos) || atEnd(stream) || nextByte(stream)!='B') return 194;
        pos=-1;
        if(!restore(stream,&pos) || nextByte(stream)!='x' || closeStream(stream)) return 195;
        HANDLE source=CreateFileW(L"C:\\home\\user\\hk-io-test.tmp",0xa0000000,1,0,3,0,0);
        HANDLE mapped=CreateFileMappingW(source,0,0x20,0,0,0);
        if(!mapped || !CloseHandle(source)) return 181;
        if(MapViewOfFile(mapped,2,0,0,0) || GetLastError()!=5) return 182;
        char *rxfile=MapViewOfFile(mapped,0x24,0,0,0);
        if(!rxfile || !CloseHandle(mapped) || rxfile[2]!='x' || rxfile[5]!='F' ||
           VirtualQuery(rxfile,&info,sizeof info)!=48 || info.protect!=0x20 ||
           VirtualProtect(rxfile,4096,4,&n) || !UnmapViewOfFile(rxfile)) return 183;
        REPORT("HKOS_RX_FILE_OK\r\n");
        REPORT("HKOS_CRT_POSITION_OK\r\n");
    }
#endif
    REPORT("HKOS_WIN_WRITE_OK\r\n");
    ov.offset=0;
    HANDLE file = CreateFileW(L"e:\\HKPROBE.TXT",0x80000000,1,0,3,0,0);
    if (file == (HANDLE)-1) return 11;
    if (!ReadFile(file,data,10,&n,0) || n != 10) return 12;
    for (int i=0;i<10;i++) if (data[i] != "HKOS-FIRST"[i]) return 13;
    HANDLE asyncFile = CreateFileW(L"E:\\HKPROBE.TXT",0x80000000,1,0,3,0x40000000,0);
    if (asyncFile == (HANDLE)-1) return 14;
#ifdef _WIN64
    Word key=0, tag=0x1234567887654321ULL;
    HANDLE early=0;
    if (!DuplicateHandle(self,asyncFile,self,&early,0,0,2)) return 123;
    HANDLE port=CreateIoCompletionPort(asyncFile,0,tag,0), alias=0;
    Overlap *done=0;
    if (!port || !DuplicateHandle(self,port,self,&alias,0,0,2) || alias==port) return 101;
    if (CreateIoCompletionPort(asyncFile,alias,7,0) || GetLastError()!=87) return 102;
    if (CreateIoCompletionPort(early,alias,42,0) || GetLastError()!=87) return 124;
    HANDLE independent=CreateFileW(L"E:\\HKPROBE.TXT",0x80000000,1,0,3,0x40000000,0);
    if (independent==(HANDLE)-1 || CreateIoCompletionPort(independent,alias,42,0)!=alias) return 125;
    if (!ReadFile(independent,data,10,&n,&ov) || !CloseHandle(independent)) return 126;
    if (!GetQueuedCompletionStatus(alias,&n,&key,&done,0) || n!=10 || key!=42 || done!=&ov) return 127;
    if (!CloseHandle(asyncFile)) return 128;
    asyncFile=early;
    if (!ReadFile(asyncFile,data,10,&n,&ov) || !GetQueuedCompletionStatus(alias,&n,&key,&done,0) ||
        n!=10 || key!=tag || done!=&ov) return 129;
    REPORT("HKOS_EARLY_ALIAS_OK\r\n");
    HANDLE copyFile=0;
    if (!DuplicateHandle(self,asyncFile,self,&copyFile,0,0,2) || !CloseHandle(asyncFile)) return 110;
    asyncFile=copyFile;
    if (CreateIoCompletionPort(asyncFile,alias,5,0) || GetLastError()!=87) return 111;
    if (!PostQueuedCompletionStatus(port,3,7,0) || !CloseHandle(port)) return 103;
    if (PostQueuedCompletionStatus(port,1,1,0) || GetLastError()!=6) return 104;
#endif
    if (!ReadFile(asyncFile,data,10,&n,&ov) || n!=10 || (DWORD)ov.count!=10) return 15;
#ifdef _WIN64
    if (!GetQueuedCompletionStatus(alias,&n,&key,&done,0) || n!=3 || key!=7 || done) return 105;
    if (!GetQueuedCompletionStatus(alias,&n,&key,&done,0) || n!=10 || key!=tag || done!=&ov) return 106;
    if (GetQueuedCompletionStatus(alias,&n,&key,&done,0) || GetLastError()!=258 || done) return 107;
    if (!CloseHandle(alias) || CloseHandle(alias)) return 108;
    if (CreateIoCompletionPort(asyncFile,0,9,0) || GetLastError()!=87) return 109;
    REPORT("HKOS_FILE_ALIAS_OK\r\n");
    HANDLE pipe=CreateNamedPipeA("\\\\.\\pipe\\hkcancel",0x40000003,0,1,512,512,0,0);
    if (pipe==(HANDLE)-1) return 112;
    port=CreateIoCompletionPort(pipe,0,tag,0);
    Overlap request={0}, fake={0};
    fake.status=0x103;
    if (!port || ConnectNamedPipe(pipe,&request) || GetLastError()!=997) return 113;
    if (CancelIoEx(pipe,&fake) || GetLastError()!=1168 || fake.status!=0x103) return 114;
    if (!CancelIoEx(pipe,&request) || request.status!=0xc0000120UL) return 115;
    if (GetQueuedCompletionStatus(port,&n,&key,&done,0) || GetLastError()!=995 ||
        done!=&request || n || key!=tag) return 116;
    if (CancelIoEx(pipe,0) || GetLastError()!=1168) return 117;
    if (ConnectNamedPipe(pipe,&request) || GetLastError()!=997 || !CancelIo(pipe)) return 118;
    if (GetQueuedCompletionStatus(port,&n,&key,&done,0) || GetLastError()!=995 || done!=&request) return 119;
    if (!CloseHandle(pipe) || !CloseHandle(port)) return 120;
    REPORT("HKOS_PIPE_CANCEL_OK\r\n");
    REPORT("HKOS_IOCP_LIFETIME_OK\r\n");
#endif
    REPORT("HKOS_WIN_FD_READY\r\n");
    Sleep(4000);
    n=99;
    if (ReadFile(file,data,10,&n,0)) return 16;
    if (GetLastError()!=1117 || n!=0) return 17;
    n=99;
    if (ReadFile(asyncFile,data,10,&n,&ov)) return 18;
    if (GetLastError()!=1117 || n!=0 || ov.count || (DWORD)ov.status!=0xc0000185UL) return 19;
    if (!CloseHandle(file) || !CloseHandle(asyncFile)) return 20;
    REPORT("HKOS_WIN_FD_EIO\r\n");
    return 0;
}
