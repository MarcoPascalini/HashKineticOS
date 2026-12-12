/* Author: Marco PASCALINI , Donate for a coffee or more on  Paypal: marco@pascalini.com . Thank you. */
/* HKOS D1 network probe: TCP client, UDP datagrams and glibc name resolution from a Linux program.
   usage: d1net <ipv4> <tcp-port> <udp-port> <hostname> */
#define _GNU_SOURCE
#include <arpa/inet.h>
#include <netdb.h>
#include <poll.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <unistd.h>
static int num(const char *s) { int v = 0; while (*s >= '0' && *s <= '9') v = v * 10 + (*s++ - '0'); return v; }
int main(int argc, char **argv) {
    if (argc < 5) return 2;
    struct sockaddr_in a = { .sin_family = AF_INET, .sin_port = htons(num(argv[2])) }; inet_pton(AF_INET, argv[1], &a.sin_addr);
    int t = socket(AF_INET, SOCK_STREAM, 0); int c = connect(t, (struct sockaddr *)&a, sizeof a);
    const char *req = "GET /d1 HTTP/1.0\r\nHost: test\r\n\r\n"; write(t, req, strlen(req));
    char buf[512] = {0}; int n = 0, r; while (n < (int)sizeof buf - 1 && (r = read(t, buf + n, sizeof buf - 1 - n)) > 0) n += r;
    struct sockaddr_in me; socklen_t ml = sizeof me; getsockname(t, (struct sockaddr *)&me, &ml); close(t);
    printf("D1N tcp connect=%d bytes=%d local_port=%d %s\n", c, n, ntohs(me.sin_port), c == 0 && strstr(buf, "hkos-tcp-ok") ? "OK" : "BAD");
    int u = socket(AF_INET, SOCK_DGRAM, 0); a.sin_port = htons(num(argv[3]));
    sendto(u, "hkos-udp-ping", 13, 0, (struct sockaddr *)&a, sizeof a);
    struct pollfd pf = { u, POLLIN, 0 }; int pr = poll(&pf, 1, 5000);
    char ub[64] = {0}; struct sockaddr_in from; socklen_t fl = sizeof from; int ur = recvfrom(u, ub, sizeof ub - 1, 0, (struct sockaddr *)&from, &fl);
    printf("D1N udp poll=%d reply='%s' from_port=%d %s\n", pr, ub, ntohs(from.sin_port), pr == 1 && ur > 0 && !strcmp(ub, "hkos-udp-pong") && ntohs(from.sin_port) == num(argv[3]) ? "OK" : "BAD");
    struct addrinfo hints = { .ai_family = AF_INET, .ai_socktype = SOCK_STREAM }, *res = 0;
    int g = getaddrinfo(argv[4], "80", &hints, &res); char ip[64] = "-";
    if (g == 0) inet_ntop(AF_INET, &((struct sockaddr_in *)res->ai_addr)->sin_addr, ip, sizeof ip);
    printf("D1N dns getaddrinfo(%s)=%d ip=%s %s\n", argv[4], g, ip, g == 0 ? "OK" : "BAD");
    printf("D1N DONE\n");
    return 0;
}
