#define _GNU_SOURCE
#include <pthread.h>
#include <errno.h>
#include <stdio.h>
#include <time.h>
#include <unistd.h>
#include <sys/syscall.h>
#include <stdint.h>
#include <sched.h>
#include <fcntl.h>
#include <sys/stat.h>
#include <sys/resource.h>
static pthread_mutex_t m;
static void *worker(void *unused){(void)unused; return (void *)(long)pthread_mutex_lock(&m);}
int main(void){pthread_mutexattr_t a; pthread_t t; void *r; struct timespec deadline;
 struct timespec c0,c1,res;
 struct stat st; struct rlimit rl;
 uint64_t high=UINT64_C(1)<<32;
 if(syscall(SYS_newfstatat,(uint64_t)(uint32_t)AT_FDCWD,"",&st,AT_EMPTY_PATH)||!S_ISDIR(st.st_mode))return 21;
 int fd=syscall(SYS_dup,high|1); if(fd<0)return 22;
 if(syscall(SYS_dup2,high|1,high|(unsigned)fd)!=fd)return 23;
 if(syscall(SYS_dup3,high|1,high|(unsigned)fd,high|O_CLOEXEC)!=fd)return 24;
 if(syscall(SYS_fstat,high|(unsigned)fd,&st))return 29;
 if(syscall(SYS_fcntl,high|(unsigned)fd,high|F_GETFD)!=FD_CLOEXEC)return 30;
 if(syscall(SYS_close,high|(unsigned)fd))return 25;
 int pp[2]; if(syscall(SYS_pipe2,pp,high|O_CLOEXEC))return 31;
 char byte=0; if(syscall(SYS_write,high|(unsigned)pp[1],"X",1)!=1||syscall(SYS_read,high|(unsigned)pp[0],&byte,1)!=1||byte!='X')return 32;
 close(pp[0]);close(pp[1]);
 if(syscall(SYS_prlimit64,high,high|RLIMIT_NOFILE,0,&rl))return 26;
 struct timespec zero={0,0};
 if(syscall(SYS_clock_nanosleep,high|CLOCK_MONOTONIC,high,&zero,0))return 27;
 if(syscall(SYS_access,".",high|F_OK))return 28;
 if(syscall(SYS_clock_gettime,(uint64_t)1<<32|CLOCK_MONOTONIC,&c0)||syscall(SYS_clock_getres,CLOCK_MONOTONIC,&res)||res.tv_sec<0||res.tv_nsec<0||res.tv_nsec>=1000000000)return 18;
 if(syscall(SYS_clock_gettime,CLOCK_MONOTONIC,&c1)||c1.tv_sec<c0.tv_sec||(c1.tv_sec==c0.tv_sec&&c1.tv_nsec<c0.tv_nsec))return 19;
 if(syscall(SYS_clock_gettime,CLOCK_THREAD_CPUTIME_ID,&c1)||c1.tv_nsec<0||c1.tv_nsec>=1000000000)return 20;
 void *head=0; size_t len=0;
 if(syscall(SYS_get_robust_list,0,&head,&len)||!head||len!=24)return 8;
 if(syscall(SYS_get_robust_list,(uint64_t)1<<32,&head,&len)||len!=24)return 9;
 errno=0; if(syscall(SYS_get_robust_list,-1,&head,&len)!=-1||errno!=ESRCH)return 10;
 struct sched_param sp={0}; struct timespec quantum; cpu_set_t cpus;
 if(syscall(SYS_sched_getscheduler,(uint64_t)1<<32)!=SCHED_OTHER)return 11;
 if(syscall(SYS_sched_getparam,(uint64_t)1<<32,&sp)||sp.sched_priority)return 12;
 if(syscall(SYS_sched_rr_get_interval,(uint64_t)1<<32,&quantum))return 13;
 if(syscall(SYS_sched_getaffinity,(uint64_t)1<<32,sizeof(cpus),&cpus)<=0)return 14;
 if(syscall(SYS_sched_setaffinity,(uint64_t)1<<32,sizeof(cpus),&cpus))return 15;
 if(syscall(SYS_sched_setparam,(uint64_t)1<<32,&sp))return 16;
 if(syscall(SYS_sched_setscheduler,(uint64_t)1<<32,SCHED_OTHER,&sp))return 17;
 if(pthread_mutexattr_init(&a)||pthread_mutexattr_setrobust(&a,PTHREAD_MUTEX_ROBUST)||pthread_mutex_init(&m,&a))return 1;
 if(pthread_create(&t,0,worker,0)||pthread_join(t,&r)||r)return 2;
 clock_gettime(CLOCK_REALTIME,&deadline); deadline.tv_sec+=5;
 if(pthread_mutex_timedlock(&m,&deadline)!=EOWNERDEAD)return 3;
 if(pthread_mutex_consistent(&m)||pthread_mutex_unlock(&m)||pthread_mutex_lock(&m)||pthread_mutex_unlock(&m))return 4;
 if(pthread_create(&t,0,worker,0)||pthread_join(t,&r)||r)return 5;
 if(pthread_mutex_lock(&m)!=EOWNERDEAD||pthread_mutex_unlock(&m)||pthread_mutex_lock(&m)!=ENOTRECOVERABLE)return 6;
 if(pthread_mutex_destroy(&m))return 7;
 volatile unsigned long v=1; struct timespec start,now; clock_gettime(CLOCK_MONOTONIC,&start);
 do {for(int i=0;i<100000;i++)v=v*33+1;clock_gettime(CLOCK_MONOTONIC,&now);}while((now.tv_sec-start.tv_sec)*1000+(now.tv_nsec-start.tv_nsec)/1000000<3000);
 puts("LINUX_ROBUST PASS");return 0;}
