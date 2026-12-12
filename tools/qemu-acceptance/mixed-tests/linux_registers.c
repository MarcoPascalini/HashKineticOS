#define _GNU_SOURCE
#include <asm/prctl.h>
#include <sys/syscall.h>
#include <unistd.h>
#include <stdint.h>
#include <pthread.h>
static void *worker(void *arg) {
    uint64_t marker=(uintptr_t)arg, old=0, gs=0, fs=0, now=0, value;
    int bad=0;
    if(syscall(SYS_arch_prctl,ARCH_GET_GS,&old) || syscall(SYS_arch_prctl,ARCH_GET_FS,&fs)) return (void*)1;
    if(syscall(SYS_arch_prctl,ARCH_SET_GS,&marker)) return (void*)2;
    for(int i=0;i<60;i++) {
        usleep(50000);
        __asm__ volatile("movq %%gs:0,%0":"=r"(value)::"memory");
        if(syscall(SYS_arch_prctl,ARCH_GET_GS,&gs)||syscall(SYS_arch_prctl,ARCH_GET_FS,&now)||gs!=(uintptr_t)&marker||now!=fs||value!=marker) {bad=3;break;}
    }
    if(syscall(SYS_arch_prctl,ARCH_SET_GS,old)) return (void*)4;
    return (void*)(uintptr_t)bad;
}
int main(void) {
    pthread_t a,b; void *x,*y;
    if(pthread_create(&a,0,worker,(void*)42)||pthread_create(&b,0,worker,(void*)43)) return 1;
    if(pthread_join(a,&x)||pthread_join(b,&y)||x||y) return 2;
    return write(1,"LINUX_REGISTERS PASS\n",21)==21?0:3;
}
