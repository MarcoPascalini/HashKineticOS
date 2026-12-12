#include <pthread.h>
#include <stdint.h>
#include <unistd.h>
#include <sys/syscall.h>
#include <sys/prctl.h>
#include <string.h>
static void *worker(void *arg) {
    char name[16]={0};
    if(syscall(SYS_gettid)==getpid()) return (void*)99;
    if(prctl(PR_SET_NAME,"mix-worker",0,0,0)||prctl(PR_GET_NAME,name,0,0,0)||strcmp(name,"mix-worker")) return (void*)98;
    sleep(3); return arg;
}
int main(void) {
    pthread_t a,b; void *x=0,*y=0;
    if(pthread_create(&a,0,worker,(void*)42)||pthread_create(&b,0,worker,(void*)43)) return 1;
    if(pthread_join(a,&x)||pthread_join(b,&y)||x!=(void*)42||y!=(void*)43) return 2;
    return write(1,"LINUX_THREADS PASS\n",19)==19?0:3;
}
