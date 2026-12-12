/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS D1 completion probe: real-time signals, FPU state across handlers, job control, symlinks,
   /proc, shared memory across processes, Unix sockets, poll/select. Prints "D1X <check> ... OK|BAD". */
#define _GNU_SOURCE
#include <errno.h>
#include <fcntl.h>
#include <poll.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <sys/select.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>
#define R(name, ok, ...) do { printf("D1X " name " " __VA_ARGS__); printf(" %s\n", (ok) ? "OK" : "BAD"); fflush(stdout); } while (0)

static volatile int rt_order[8], rt_n, rt_vals[8];
static void on_rt(int s, siginfo_t *si, void *u) { (void)u; if (rt_n < 8) { rt_order[rt_n] = s; rt_vals[rt_n] = si->si_value.sival_int; rt_n++; } }
static volatile double fpu_seen;
static void on_fpu(int s) { (void)s; volatile double x = 0; for (int i = 1; i < 2000; i++) x += 1.0 / i; fpu_seen = x; }
static double harmonic(int n) { double x = 0; for (int i = 1; i <= n; i++) x += 1.0 / i; return x; }

int main(void) {
    /* --- real-time signals: queued, ordered, with values --- */
    struct sigaction sa; memset(&sa, 0, sizeof sa); sa.sa_sigaction = on_rt; sa.sa_flags = SA_SIGINFO;
    sigaction(SIGRTMIN, &sa, 0); sigaction(SIGRTMIN + 1, &sa, 0);
    sigset_t s; sigemptyset(&s); sigaddset(&s, SIGRTMIN); sigaddset(&s, SIGRTMIN + 1); sigprocmask(SIG_BLOCK, &s, 0);
    union sigval v;
    v.sival_int = 11; sigqueue(getpid(), SIGRTMIN + 1, v);
    v.sival_int = 21; sigqueue(getpid(), SIGRTMIN, v);
    v.sival_int = 22; sigqueue(getpid(), SIGRTMIN, v);
    sigset_t pend; sigpending(&pend);
    int pending_ok = sigismember(&pend, SIGRTMIN) && sigismember(&pend, SIGRTMIN + 1);
    sigprocmask(SIG_UNBLOCK, &s, 0);
    R("rt signals queued", pending_ok && rt_n == 3 && rt_order[0] == SIGRTMIN && rt_vals[0] == 21 && rt_vals[1] == 22 && rt_order[2] == SIGRTMIN + 1 && rt_vals[2] == 11,
      "n=%d first=%d values=%d,%d,%d", rt_n, rt_order[0] - SIGRTMIN, rt_vals[0], rt_vals[1], rt_vals[2]);
    sigprocmask(SIG_BLOCK, &s, 0); v.sival_int = 77; sigqueue(getpid(), SIGRTMIN + 1, v);
    siginfo_t si; struct timespec ts = {1, 0}; int got = sigtimedwait(&s, &si, &ts);
    struct timespec t0 = {0, 50000000}; int none = sigtimedwait(&s, &si, &t0);
    R("sigtimedwait", got == SIGRTMIN + 1 && si.si_value.sival_int == 77 && none == -1 && errno == EAGAIN, "got=%d value=%d timeout=%d", got - SIGRTMIN, si.si_value.sival_int, none);
    sigprocmask(SIG_UNBLOCK, &s, 0);

    /* --- FPU/SSE registers survive a handler that uses them --- */
    signal(SIGUSR2, on_fpu);
    volatile double a = 1.5, b = 2.25; double before = a * b;
    register double keep asm("xmm7") = 3.75; asm volatile("" : "+x"(keep));
    raise(SIGUSR2);
    asm volatile("" : "+x"(keep));
    double after = a * b;
    R("fpu state across handler", fpu_seen > 8.17 && fpu_seen < 8.18 && after == before && keep == 3.75 && harmonic(10) > 2.92, "handler=%.4f keep=%.2f", fpu_seen, keep);

    /* --- job control: stop, continue, process groups --- */
    pid_t c = fork();
    if (c == 0) { setpgid(0, 0); for (int i = 0; i < 400; i++) usleep(10000); _exit(3); }
    setpgid(c, c);
    usleep(100000);
    int st = 0; kill(c, SIGSTOP); pid_t w = waitpid(c, &st, WUNTRACED);
    int stopped = w == c && WIFSTOPPED(st) && WSTOPSIG(st) == SIGSTOP;
    kill(c, SIGCONT); w = waitpid(c, &st, WCONTINUED); int cont = w == c && WIFCONTINUED(st);
    kill(-c, SIGTERM); waitpid(c, &st, 0);
    R("job control stop/continue/group kill", stopped && cont && WIFSIGNALED(st) && WTERMSIG(st) == SIGTERM && getpgid(c) == -1, "stopped=%d continued=%d", stopped, cont);
    c = fork(); if (c == 0) { pid_t sid = setsid(); _exit(sid == getpid() && getsid(0) == getpid() && getpgrp() == getpid() ? 0 : 1); }
    waitpid(c, &st, 0); R("setsid new session", WIFEXITED(st) && WEXITSTATUS(st) == 0, "exit=%d", WEXITSTATUS(st));
    c = fork(); if (c == 0) { raise(SIGTSTP); _exit(4); }
    waitpid(c, &st, WUNTRACED); int tstp = WIFSTOPPED(st) && WSTOPSIG(st) == SIGTSTP; kill(c, SIGCONT); waitpid(c, &st, 0);
    R("SIGTSTP suspends then resumes", tstp && WIFEXITED(st) && WEXITSTATUS(st) == 4, "stopped=%d exit=%d", tstp, WEXITSTATUS(st));

    /* --- symbolic links --- */
    mkdir("/home/user/d1x", 0755); unlink("/home/user/d1x/target.txt"); unlink("/home/user/d1x/link"); unlink("/home/user/d1x/dirlink");
    int fd = open("/home/user/d1x/target.txt", O_CREAT | O_WRONLY | O_TRUNC, 0644); write(fd, "linked-data\n", 12); close(fd);
    int sl = symlink("target.txt", "/home/user/d1x/link"); symlink("/home/user/d1x", "/home/user/d1x/dirlink");
    char lb[128] = {0}; ssize_t ll = readlink("/home/user/d1x/link", lb, sizeof lb - 1);
    struct stat ls, fs2; lstat("/home/user/d1x/link", &ls); stat("/home/user/d1x/link", &fs2);
    char rb[32] = {0}; fd = open("/home/user/d1x/dirlink/dirlink/link", O_RDONLY); read(fd, rb, 11); close(fd);
    errno = 0; int loop_ok = symlink("loop", "/home/user/d1x/loop") == 0 && open("/home/user/d1x/loop", O_RDONLY) == -1 && errno == ELOOP; unlink("/home/user/d1x/loop");
    R("symlinks", sl == 0 && ll == 10 && !strcmp(lb, "target.txt") && S_ISLNK(ls.st_mode) && S_ISREG(fs2.st_mode) && fs2.st_size == 12 && !strcmp(rb, "linked-data") && loop_ok,
      "readlink='%s' lnk=%d reg=%d via-dirlinks='%s' eloop=%d", lb, S_ISLNK(ls.st_mode), S_ISREG(fs2.st_mode), rb, loop_ok);
    int rn = rename("/home/user/d1x/target.txt", "/home/user/d1x/renamed.txt"); struct stat rs;
    R("rename", rn == 0 && stat("/home/user/d1x/renamed.txt", &rs) == 0 && rs.st_size == 12 && access("/home/user/d1x/target.txt", F_OK) == -1, "rc=%d", rn);
    errno = 0; int hl = link("/home/user/d1x/renamed.txt", "/home/user/d1x/hard");
    R("hard link refused cleanly", hl == -1 && errno == EPERM, "errno=%d", errno);

    /* --- /proc --- */
    char pb[4096]; FILE *f = fopen("/proc/self/status", "r"); size_t n = f ? fread(pb, 1, sizeof pb - 1, f) : 0; if (f) fclose(f); pb[n] = 0;
    char want[64]; snprintf(want, sizeof want, "Pid:\t%d\n", getpid());
    int status_ok = strstr(pb, want) && strstr(pb, "Name:\td1full") && strstr(pb, "VmRSS:");
    f = fopen("/proc/self/maps", "r"); n = f ? fread(pb, 1, sizeof pb - 1, f) : 0; if (f) fclose(f); pb[n] = 0; int maps_ok = n > 0 && strstr(pb, "r-xp") && strstr(pb, "[heap]");
    f = fopen("/proc/self/cmdline", "r"); n = f ? fread(pb, 1, sizeof pb - 1, f) : 0; if (f) fclose(f); int cmd_ok = n > 0 && strstr(pb, "d1full");
    char ex[256] = {0}; readlink("/proc/self/exe", ex, sizeof ex - 1);
    char fdl[64] = {0}; int pfd = open("/home/user/d1x/renamed.txt", O_RDONLY); char pp[64]; snprintf(pp, sizeof pp, "/proc/self/fd/%d", pfd); readlink(pp, fdl, sizeof fdl - 1); close(pfd);
    long cpus = sysconf(_SC_NPROCESSORS_ONLN); long pages = sysconf(_SC_PHYS_PAGES);
    f = fopen("/proc/cpuinfo", "r"); n = f ? fread(pb, 1, sizeof pb - 1, f) : 0; if (f) fclose(f); pb[n] = 0; int cpu_ok = strstr(pb, "processor\t: 0") && strstr(pb, "flags");
    f = fopen("/proc/meminfo", "r"); n = f ? fread(pb, 1, sizeof pb - 1, f) : 0; if (f) fclose(f); pb[n] = 0; int mem_ok = strstr(pb, "MemTotal:") != 0;
    R("/proc self files", status_ok && maps_ok && cmd_ok && strstr(ex, "d1full") && !strcmp(fdl, "/home/user/d1x/renamed.txt"), "exe=%s fd=%s", ex, fdl);
    R("/proc system files", cpu_ok && mem_ok && cpus >= 1 && pages > 1000, "cpus=%ld pages=%ld", cpus, pages);

    /* --- shared memory written by several processes --- */
    volatile int *shm = mmap(0, 8192, PROT_READ | PROT_WRITE, MAP_SHARED | MAP_ANONYMOUS, -1, 0);
    shm[0] = 1; shm[1024] = 0;
    pid_t kids[3];
    for (int k = 0; k < 3; k++) { kids[k] = fork(); if (kids[k] == 0) { for (int i = 0; i < 1000; i++) __sync_fetch_and_add(&shm[1024], 1); shm[1 + k] = 100 + k; _exit(0); } }
    for (int k = 0; k < 3; k++) waitpid(kids[k], &st, 0);
    R("shared anonymous memory across fork", shm[1024] == 3000 && shm[1] == 100 && shm[2] == 101 && shm[3] == 102, "counter=%d", shm[1024]);
    int sfd = shm_open("/d1x-shm", O_CREAT | O_RDWR | O_TRUNC, 0600); int tr = ftruncate(sfd, 4096);
    char *m1 = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, sfd, 0);
    c = fork(); if (c == 0) { int f2 = shm_open("/d1x-shm", O_RDWR, 0); char *m2 = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, f2, 0); strcpy(m2, "from-child"); _exit(m2 == MAP_FAILED); }
    waitpid(c, &st, 0); int seen = m1 != MAP_FAILED && !strcmp(m1, "from-child"); msync(m1, 4096, MS_SYNC);
    char back[16] = {0}; pread(sfd, back, 10, 0); shm_unlink("/d1x-shm");
    R("shared file mapping (shm_open) between processes", tr == 0 && seen && !strcmp(back, "from-child"), "mapped='%s' file='%s'", m1 != MAP_FAILED ? m1 : "", back);

    /* --- Unix sockets and poll/select --- */
    int sv[2]; int sp = socketpair(AF_UNIX, SOCK_STREAM, 0, sv);
    c = fork(); if (c == 0) { close(sv[0]); char x[16] = {0}; read(sv[1], x, 4); write(sv[1], "pong", 4); _exit(strcmp(x, "ping") != 0); }
    close(sv[1]); write(sv[0], "ping", 4); struct pollfd pf = { sv[0], POLLIN, 0 }; int pr = poll(&pf, 1, 3000); char y[8] = {0}; read(sv[0], y, 4); waitpid(c, &st, 0);
    R("socketpair + poll", sp == 0 && pr == 1 && (pf.revents & POLLIN) && !strcmp(y, "pong") && WEXITSTATUS(st) == 0, "poll=%d got=%s", pr, y);
    int ls_ = socket(AF_UNIX, SOCK_STREAM | SOCK_CLOEXEC, 0); struct sockaddr_un ua; memset(&ua, 0, sizeof ua); ua.sun_family = AF_UNIX; strcpy(ua.sun_path, "/home/user/d1x/sock");
    int bd = bind(ls_, (struct sockaddr *)&ua, sizeof ua), li = listen(ls_, 4);
    c = fork(); if (c == 0) { int cs = socket(AF_UNIX, SOCK_STREAM, 0); int cr = connect(cs, (struct sockaddr *)&ua, sizeof ua); send(cs, "hello-unix", 10, 0); char z[8] = {0}; recv(cs, z, 3, 0); _exit(cr != 0 || strcmp(z, "ack")); }
    fd_set rf; FD_ZERO(&rf); FD_SET(ls_, &rf); struct timeval tv = {3, 0}; int sr = select(ls_ + 1, &rf, 0, 0, &tv);
    int as = accept(ls_, 0, 0); char ub[16] = {0}; recv(as, ub, 10, MSG_WAITALL); send(as, "ack", 3, 0); waitpid(c, &st, 0);
    R("unix socket bind/listen/accept/connect + select", bd == 0 && li == 0 && sr == 1 && as >= 0 && !strcmp(ub, "hello-unix") && WIFEXITED(st) && WEXITSTATUS(st) == 0, "select=%d got=%s", sr, ub);
    fcntl(ls_, F_SETFL, O_NONBLOCK); errno = 0; int ag = accept(ls_, 0, 0);
    R("nonblocking accept", ag == -1 && errno == EAGAIN, "errno=%d", errno);
    printf("D1X DONE\n");
    return 0;
}
