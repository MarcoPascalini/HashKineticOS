#include <fcntl.h>
#include <unistd.h>
#include <string.h>
#include <time.h>
#include <stdint.h>
static uint64_t ms(void){struct timespec t;clock_gettime(CLOCK_MONOTONIC,&t);return (uint64_t)t.tv_sec*1000+t.tv_nsec/1000000;}
int main(void){const char req[]="HKOS-WIN-71",ack[]="HKOS-LINUX-71";char b[sizeof req];uint64_t start=ms();volatile unsigned long v=1;int seen=0;
 while(ms()-start<8000){for(unsigned i=0;i<10000;i++)v=v*33+1;
  if(!seen){int fd=open("/home/user/hk71-request",O_RDONLY);if(fd>=0){ssize_t n=read(fd,b,sizeof b);close(fd);if(n==sizeof b){if(memcmp(b,req,sizeof b))return 2;fd=open("/home/user/hk71-response",O_WRONLY|O_CREAT|O_EXCL,0600);if(fd<0)return 3;if(write(fd,ack,sizeof ack)!=sizeof ack||close(fd))return 4;seen=1;}}}
  if(seen&&ms()-start>=3000)return 0;
 }return 5;}
