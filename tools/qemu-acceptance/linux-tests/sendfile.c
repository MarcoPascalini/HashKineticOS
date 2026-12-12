/* Author: Marco PASCALINI , Donate for a coffee or more on Paypal: marco@pascalini.com . Thank you. */
/* Freestanding Linux x86-64 syscall probe; exercises real sendfile file offsets. */
typedef long I64;
static I64 call4(I64 n,I64 a,I64 b,I64 c,I64 d) {
    register I64 r10 __asm__("r10")=d; I64 ret;
    __asm__ volatile("syscall" : "=a"(ret) : "a"(n),"D"(a),"S"(b),"d"(c),"r"(r10) : "rcx","r11","memory"); return ret;
}
void _start(void) {
    static const char path[]="/opt/linux/sendfile-data";
    static const char ok[]="\nSEND_FILE_OFFSET_OK\n";
    static const char bad[]="\nSEND_FILE_OFFSET_BAD\n";
    I64 fd=call4(257,-100,(I64)path,0,0), off=2;
    int passed=fd>=0 && call4(8,fd,1,0,0)==1;
    passed &= call4(40,1,fd,(I64)&off,4)==4 && off==6 && call4(8,fd,0,1,0)==1;
    passed &= call4(40,1,fd,0,2)==2 && call4(8,fd,0,1,0)==3;
    off=-1; passed &= call4(40,1,fd,(I64)&off,1)==-22 && off==-1;
    passed &= call4(40,1,-1,0,1)==-9;
    passed &= call4(40,-1,fd,0,1)==-9 && call4(8,fd,0,1,0)==3;
    passed &= call4(40,1,fd,1,1)==-14 && call4(8,fd,0,1,0)==3;
    if(passed) call4(1,1,(I64)ok,sizeof(ok)-1,0); else call4(1,1,(I64)bad,sizeof(bad)-1,0);
    call4(60,passed?0:1,0,0,0);
    for(;;) {}
}
