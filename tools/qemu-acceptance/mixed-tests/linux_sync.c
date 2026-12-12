#define _GNU_SOURCE
#include <pthread.h>
#include <unistd.h>
#include <stdint.h>
#include <time.h>
#include <errno.h>
static pthread_mutex_t lock=PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t cv=PTHREAD_COND_INITIALIZER;
static unsigned count;
static void *worker(void *arg){
 for(unsigned i=0;i<100;i++){
  if(pthread_mutex_lock(&lock))return (void*)1;
  while((count&1)!=(uintptr_t)arg){struct timespec t;clock_gettime(CLOCK_REALTIME,&t);t.tv_sec+=5;if(pthread_cond_timedwait(&cv,&lock,&t)){pthread_mutex_unlock(&lock);return (void*)2;}}
  count++;pthread_cond_broadcast(&cv);pthread_mutex_unlock(&lock);usleep(10000);
 }return 0;
}
int main(void){pthread_t a,b;void *x,*y;struct timespec t;clock_gettime(CLOCK_REALTIME,&t);pthread_mutex_lock(&lock);int r=pthread_cond_timedwait(&cv,&lock,&t);pthread_mutex_unlock(&lock);if(r!=ETIMEDOUT)return 1;if(pthread_create(&a,0,worker,0)||pthread_create(&b,0,worker,(void*)1))return 2;if(pthread_join(a,&x)||pthread_join(b,&y)||x||y||count!=200)return 3;return write(1,"LINUX_SYNC PASS\n",16)==16?0:4;}
