#include <time.h>
static int busy(void) { struct timespec a,b; if(clock_gettime(CLOCK_MONOTONIC,&a)) return 1; volatile unsigned x=1; do { for(unsigned i=0;i<10000;i++) x=x*1664525u+1013904223u; if(clock_gettime(CLOCK_MONOTONIC,&b)) return 1; } while((b.tv_sec-a.tv_sec)*1000000000LL+b.tv_nsec-a.tv_nsec<3000000000LL); return 0; }
#include <unistd.h>
#include <dlfcn.h>
int main(void) { if(busy()) return 5;
 void *h=dlopen("libc.so.6",RTLD_NOW); if(!h) return 2;
 pid_t (*getpid_fn)(void)= (pid_t (*)(void))dlsym(h,"getpid");
 if(!getpid_fn || getpid_fn()!=getpid()) return 3;
 for(int i=0;i<5;i++){ if(write(1,"LINUX_DSO PASS\n",15)!=15) return 4; sleep(1); }
 return dlclose(h)!=0;
}
