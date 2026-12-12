/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS D1 probe, part 3: hard links, epoll/eventfd/memfd, pseudo-terminals, SIGTTIN/SIGTTOU,
   TCP servers and IPv6 UDP from a Linux program.
   usage: d1more local | d1more server <port> | d1more udp6 <ipv6> <port> */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <errno.h>
#include <fcntl.h>
#include <signal.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/epoll.h>
#include <sys/eventfd.h>
#include <sys/ioctl.h>
#include <sys/mman.h>
#include <sys/socket.h>
#include <sys/stat.h>
#include <sys/syscall.h>
#include <sys/wait.h>
#include <poll.h>
#include <termios.h>
#include <unistd.h>
#define R(name, cond, ...) printf("D1M " name " %s\n", ##__VA_ARGS__, (cond) ? "OK" : "BAD")
static int rd(int fd, char *b, int cap, int ms) { struct pollfd p = { fd, POLLIN, 0 }; int n = 0; while (n < cap - 1 && poll(&p, 1, ms) == 1) { int r = read(fd, b + n, cap - 1 - n); if (r <= 0) break; n += r; ms = 200; } b[n] = 0; return n; }
static const char *H = "/home/user";
static char P_[4][96];
static void links(void) {
    if (access(H, W_OK)) H = "/tmp";
    const char *nm[4] = {"hl-a", "hl-b", "hl-c", "dirlink"}; for (int i = 0; i < 4; i++) snprintf(P_[i], 96, "%s/%s", H, nm[i]);

    unlink(P_[0]); unlink(P_[1]); unlink(P_[2]);
    int f = open(P_[0], O_CREAT | O_WRONLY | O_TRUNC, 0644); write(f, "one", 3); close(f);
    int l = link(P_[0], P_[1]);
    struct stat a, b; stat(P_[0], &a); stat(P_[1], &b);
    f = open(P_[1], O_WRONLY | O_APPEND); write(f, "+two", 4); close(f);
    char buf[32] = {0}; f = open(P_[0], O_RDONLY); read(f, buf, 31); close(f);
    R("hard link link=%d nlink=%d same_ino=%d shared='%s'", l == 0 && a.st_nlink == 2 && a.st_ino == b.st_ino && !strcmp(buf, "one+two"), l, (int)a.st_nlink, a.st_ino == b.st_ino, buf);
    rename(P_[1], P_[2]); unlink(P_[0]);
    memset(buf, 0, sizeof buf); f = open(P_[2], O_RDONLY); read(f, buf, 31); close(f); stat(P_[2], &b);
    R("rename keeps data, unlink drops one name nlink=%d '%s'", !strcmp(buf, "one+two") && b.st_nlink == 1, (int)b.st_nlink, buf);
    int d = link(H, P_[3]);
    R("hard link to a directory refused errno=%d", d == -1 && (errno == EPERM || errno == EISDIR), errno);
}
static void events(void) {
    int e = eventfd(0, EFD_NONBLOCK), ep = epoll_create1(EPOLL_CLOEXEC), pp[2]; pipe(pp);
    struct epoll_event ev = { .events = EPOLLIN, .data.u64 = 7 }; epoll_ctl(ep, EPOLL_CTL_ADD, e, &ev);
    ev.events = EPOLLIN | EPOLLET; ev.data.u64 = 9; epoll_ctl(ep, EPOLL_CTL_ADD, pp[0], &ev);
    struct epoll_event out[4]; int n0 = epoll_wait(ep, out, 4, 50);
    uint64_t one = 3; write(e, &one, 8); write(pp[1], "x", 1);
    int n1 = epoll_wait(ep, out, 4, 1000); int saw7 = 0, saw9 = 0; for (int i = 0; i < n1; i++) { saw7 |= out[i].data.u64 == 7; saw9 |= out[i].data.u64 == 9; }
    int n2 = epoll_wait(ep, out, 4, 50); /* eventfd is level-triggered (still 3), pipe edge already reported */
    uint64_t v = 0; read(e, &v, 8); int again = read(e, &v, 8);
    R("epoll + eventfd + pipe idle=%d ready=%d both=%d level_vs_edge=%d count=%llu eagain=%d", n0 == 0 && n1 == 2 && saw7 && saw9 && n2 == 1 && again == -1 && errno == EAGAIN, n0, n1, saw7 && saw9, n2, (unsigned long long)3, again == -1);
    int s = eventfd(2, EFD_SEMAPHORE); uint64_t a = 0, b = 0; read(s, &a, 8); read(s, &b, 8);
    R("eventfd semaphore %llu %llu", a == 1 && b == 1, (unsigned long long)a, (unsigned long long)b);
    int m = memfd_create("hkos-test", MFD_CLOEXEC); ftruncate(m, 4096);
    char *p = mmap(0, 4096, PROT_READ | PROT_WRITE, MAP_SHARED, m, 0); strcpy(p, "memfd-shared");
    pid_t c = fork(); if (c == 0) { p[0] = 'M'; _exit(0); } waitpid(c, 0, 0);
    char buf[32] = {0}; pread(m, buf, 12, 0); char link[64] = {0}; char lp[64]; sprintf(lp, "/proc/self/fd/%d", m); readlink(lp, link, 63);
    R("memfd mmap shared with child '%s' read='%s' name=%s", p != MAP_FAILED && p[0] == 'M' && !strncmp(buf, "Memfd-shared", 12), p, buf, link);
}
static volatile int got_int;
static void on_int(int s) { (void)s; got_int = 1; }
static void ptys(void) {
    int m = posix_openpt(O_RDWR | O_NOCTTY); int g = grantpt(m), u = unlockpt(m); char *name = ptsname(m);
    R("posix_openpt/grantpt/unlockpt/ptsname %s", m >= 0 && g == 0 && u == 0 && name && !strncmp(name, "/dev/pts/", 9), name ? name : "-");
    int s = open(name, O_RDWR | O_NOCTTY); write(m, "hello\r", 6);
    char buf[128]; int n = read(s, buf, sizeof buf - 1); buf[n > 0 ? n : 0] = 0;
    char echo[128]; rd(m, echo, sizeof echo, 500);
    R("pty canonical line '%.*s' echo=%d", n == 6 && !strcmp(buf, "hello\n") && strstr(echo, "hello"), n > 0 ? n - 1 : 0, buf, strstr(echo, "hello") != 0);
    write(s, "out\n", 4); rd(m, buf, sizeof buf, 500);
    R("pty output NL->CRNL", !strcmp(buf, "out\r\n"));
    struct termios t, orig; tcgetattr(s, &t); orig = t; cfmakeraw(&t); tcsetattr(s, TCSANOW, &t); write(m, "ab", 2); n = read(s, buf, 2);
    struct winsize w = { .ws_row = 40, .ws_col = 132 }; ioctl(m, TIOCSWINSZ, &w); struct winsize w2 = {0}; ioctl(s, TIOCGWINSZ, &w2);
    R("pty raw mode read=%d winsize=%dx%d isatty=%d", n == 2 && w2.ws_col == 132 && w2.ws_row == 40 && isatty(s), n, w2.ws_col, w2.ws_row, isatty(s));
    tcsetattr(s, TCSANOW, &orig); close(s);
    /* ^C on the master signals the foreground group of the session that owns the terminal */
    int p2[2]; pipe(p2);
    pid_t c = fork();
    if (c == 0) {
        setsid(); int ts = open(name, O_RDWR); ioctl(ts, TIOCSCTTY, 0); signal(SIGINT, on_int);
        write(p2[1], "r", 1); for (int i = 0; i < 300 && !got_int; i++) usleep(10000);
        /* job control: a background group reading its terminal gets SIGTTIN (stops) */
        pid_t bg = fork();
        if (bg == 0) { setpgid(0, 0); char x; read(ts, &x, 1); _exit(9); }
        setpgid(bg, bg); int st = 0; waitpid(bg, &st, WUNTRACED);
        int ttin = WIFSTOPPED(st) && WSTOPSIG(st) == SIGTTIN; kill(bg, SIGKILL); waitpid(bg, 0, 0);
        struct termios tt; tcgetattr(ts, &tt); tt.c_lflag |= TOSTOP; tcsetattr(ts, TCSANOW, &tt);
        pid_t bw = fork();
        if (bw == 0) { setpgid(0, 0); write(ts, "bg\n", 3); _exit(8); }
        setpgid(bw, bw); waitpid(bw, &st, WUNTRACED);
        int ttou = WIFSTOPPED(st) && WSTOPSIG(st) == SIGTTOU; kill(bw, SIGKILL); waitpid(bw, 0, 0);
        pid_t bi = fork();
        if (bi == 0) { setpgid(0, 0); signal(SIGTTOU, SIG_IGN); _exit(write(ts, "ok\n", 3) == 3 ? 7 : 6); }
        setpgid(bi, bi); waitpid(bi, &st, 0); int ign = WIFEXITED(st) && WEXITSTATUS(st) == 7;
        _exit((got_int ? 1 : 0) | (ttin ? 2 : 0) | (ttou ? 4 : 0) | (ign ? 8 : 0));
    }
    char r; read(p2[0], &r, 1); usleep(50000); write(m, "\x03", 1);
    int st = 0; waitpid(c, &st, 0); int code = WIFEXITED(st) ? WEXITSTATUS(st) : -1;
    R("pty ^C -> SIGINT to foreground group", code >= 0 && (code & 1));
    R("background read of terminal -> SIGTTIN stop", code >= 0 && (code & 2));
    R("background write with TOSTOP -> SIGTTOU stop", code >= 0 && (code & 4));
    R("SIGTTOU ignored -> background write allowed", code >= 0 && (code & 8));
    close(m);
}
static void server(int port) {
    int l = socket(AF_INET6, SOCK_STREAM, 0); int one = 1; setsockopt(l, SOL_SOCKET, SO_REUSEADDR, &one, sizeof one);
    struct sockaddr_in6 a = { .sin6_family = AF_INET6, .sin6_port = htons(port), .sin6_addr = in6addr_any };
    int b = bind(l, (struct sockaddr *)&a, sizeof a), li = listen(l, 4);
    printf("D1M tcp server bind=%d listen=%d LISTENING\n", b, li); fflush(stdout);
    int ep = epoll_create1(0); struct epoll_event ev = { .events = EPOLLIN, .data.fd = l }; epoll_ctl(ep, EPOLL_CTL_ADD, l, &ev);
    for (int k = 0; k < 2; k++) {
        struct epoll_event o; int n = epoll_wait(ep, &o, 1, 60000); if (n != 1) { printf("D1M tcp accept timeout BAD\n"); break; }
        struct sockaddr_in6 peer; socklen_t pl = sizeof peer; int c = accept(l, (struct sockaddr *)&peer, &pl);
        char buf[256]; int r = rd(c, buf, sizeof buf, 5000); char reply[300]; int len = snprintf(reply, sizeof reply, "hkos-server-%d:%s", k, buf);
        write(c, reply, len); close(c);
        R("tcp server accepted connection %d (%d bytes)", c >= 0 && r > 0, k, r);
    }
    close(l); printf("D1M DONE\n");
}
static void udp6(const char *ip, int port) {
    int u = socket(AF_INET6, SOCK_DGRAM, 0); struct sockaddr_in6 a = { .sin6_family = AF_INET6, .sin6_port = htons(port) }; inet_pton(AF_INET6, ip, &a.sin6_addr);
    int s = sendto(u, "hkos-udp6-ping", 14, 0, (struct sockaddr *)&a, sizeof a);
    struct pollfd pf = { u, POLLIN, 0 }; int pr = poll(&pf, 1, 5000);
    char b[64] = {0}; struct sockaddr_in6 from; socklen_t fl = sizeof from; int r = recvfrom(u, b, 63, MSG_DONTWAIT, (struct sockaddr *)&from, &fl);
    char fs[64] = "-"; inet_ntop(AF_INET6, &from.sin6_addr, fs, sizeof fs);
    R("udp6 to [%s]:%d sent=%d poll=%d reply='%s' from=%s", s == 14 && pr == 1 && r > 0 && !strcmp(b, "hkos-udp6-pong"), ip, port, s, pr, b, fs);
    printf("D1M DONE\n");
}
int main(int argc, char **argv) {
    setvbuf(stdout, 0, _IONBF, 0);
    if (argc > 2 && !strcmp(argv[1], "server")) { server(atoi(argv[2])); return 0; }
    if (argc > 3 && !strcmp(argv[1], "udp6")) { udp6(argv[2], atoi(argv[3])); return 0; }
    links(); events(); ptys(); printf("D1M DONE\n"); return 0;
}
