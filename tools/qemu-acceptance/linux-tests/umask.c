/* Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you. */
/* Freestanding Linux x64 probe for umask, mode-at-creation, fork and exec inheritance. */
typedef long I64;
static I64 call4(I64 n,I64 a,I64 b,I64 c,I64 d) {
    register I64 r10 __asm__("r10")=d; I64 ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n),"D"(a),"S"(b),"d"(c),"r"(r10) : "rcx","r11","memory"); return ret;
}
static void finish(I64 code) { call4(60,code,0,0,0); for(;;){} }
int probe(I64 argc,char **argv) {
    static const char self[]="/opt/linux/umask-test", file[]="/home/user/umask-test-file", dir[]="/home/user/umask-test-dir";
    static const char ok[]="LINUX_UMASK_OK\n", bad[]="LINUX_UMASK_BAD\n", phase[]="exec";
    char statbuf[144];
    if(argc>1) return call4(95,0,0,0,0)==077 ? 0 : 1;
    int passed=call4(95,077,0,0,0)==022;
    I64 fd=call4(257,-100,(I64)file,0x242,0666);
    passed &= fd>=0 && call4(5,fd,(I64)statbuf,0,0)==0 && (*(unsigned int *)(statbuf+24)&0777)==0600;
    passed &= call4(258,-100,(I64)dir,0777,0)==0;
    I64 d=call4(257,-100,(I64)dir,0x10000,0);
    passed &= d>=0 && call4(5,d,(I64)statbuf,0,0)==0 && (*(unsigned int *)(statbuf+24)&0777)==0700;
    I64 child=call4(57,0,0,0,0);
    if(child==0) finish(call4(95,0,0,0,0)==077 ? 0 : 1);
    int status=0; passed &= child>0 && call4(61,child,(I64)&status,0,0)==child && status==0;
    child=call4(57,0,0,0,0);
    if(child==0) { const char *args[]={self,phase,0}; const char *env[]={0}; call4(59,(I64)self,(I64)args,(I64)env,0); finish(2); }
    status=0; passed &= child>0 && call4(61,child,(I64)&status,0,0)==child && status==0;
    if(passed) call4(1,1,(I64)ok,sizeof(ok)-1,0); else call4(1,1,(I64)bad,sizeof(bad)-1,0);
    return passed?0:1;
}
__asm__(".global _start\n_start:\n mov (%rsp),%rdi\n lea 8(%rsp),%rsi\n and $-16,%rsp\n call probe\n mov %rax,%rdi\n mov $60,%rax\n syscall\n");
