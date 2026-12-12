/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS D1 acceptance probe: threads, futex join, signals, fork/exec/wait, pipes, cloexec.
   Built on the test host (gcc -fPIE -pie) and run on HKOS against Debian 12 glibc. */
#define _GNU_SOURCE
#include <pthread.h>
#include <signal.h>
#include <stdio.h>
#include <string.h>
#include <sys/wait.h>
#include <unistd.h>
#include <fcntl.h>
static volatile int counter, got_sig;
static pthread_mutex_t m = PTHREAD_MUTEX_INITIALIZER;
static void *work(void *a) { for (int i = 0; i < 100000; i++) { pthread_mutex_lock(&m); counter++; pthread_mutex_unlock(&m); } return a; }
static void on_usr1(int s) { got_sig = s; }
int main(void) {
    pthread_t t[4];
    for (int i = 0; i < 4; i++) pthread_create(&t[i], 0, work, 0);
    for (int i = 0; i < 4; i++) pthread_join(t[i], 0);
    printf("D1 threads counter=%d %s\n", counter, counter == 400000 ? "OK" : "BAD");
    struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_handler = on_usr1; sigaction(SIGUSR1, &sa, 0);
    raise(SIGUSR1);
    printf("D1 signal handler sig=%d %s\n", got_sig, got_sig == SIGUSR1 ? "OK" : "BAD");
    sigset_t s; sigemptyset(&s); sigaddset(&s, SIGUSR1); sigprocmask(SIG_BLOCK, &s, 0); got_sig = 0; raise(SIGUSR1);
    int blocked = got_sig == 0; sigprocmask(SIG_UNBLOCK, &s, 0);
    printf("D1 signal mask blocked=%d delivered_after_unblock=%d %s\n", blocked, got_sig, blocked && got_sig == SIGUSR1 ? "OK" : "BAD");
    int p[2]; pipe2(p, O_CLOEXEC);
    pid_t c = fork();
    if (c == 0) { dup2(p[1], 1); execl("/bin/echo", "echo", "via-pipe-from-exec", (char *)0); _exit(99); }
    close(p[1]); char buf[64] = {0}; int n = 0, r; while ((r = read(p[0], buf + n, sizeof buf - 1 - n)) > 0) n += r;
    int st; waitpid(c, &st, 0);
    printf("D1 fork+exec+pipe got='%.*s' exit=%d %s\n", n > 0 ? n - 1 : 0, buf, WEXITSTATUS(st), (strncmp(buf, "via-pipe-from-exec", 18) == 0 && WIFEXITED(st) && WEXITSTATUS(st) == 0) ? "OK" : "BAD");
    c = fork(); if (c == 0) _exit(7); waitpid(c, &st, 0);
    printf("D1 exit status=%d %s\n", WEXITSTATUS(st), WIFEXITED(st) && WEXITSTATUS(st) == 7 ? "OK" : "BAD");
    c = fork(); if (c == 0) { for (;;) pause(); } kill(c, SIGTERM); waitpid(c, &st, 0);
    printf("D1 kill child signaled=%d sig=%d %s\n", WIFSIGNALED(st), WTERMSIG(st), WIFSIGNALED(st) && WTERMSIG(st) == SIGTERM ? "OK" : "BAD");
    signal(SIGPIPE, SIG_IGN); int q[2]; pipe(q); close(q[0]); int w = write(q[1], "x", 1);
    printf("D1 broken pipe write=%d %s\n", w, w == -1 ? "OK" : "BAD");
    printf("D1 DONE\n");
    return 0;
}
