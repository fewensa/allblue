#pragma once

#ifdef _WIN32
#include <winsock2.h>
#include <ws2tcpip.h>
typedef SOCKET peer_fd;
typedef int peer_len;
#define peer_close closesocket
#define PEER_INVALID INVALID_SOCKET
#else
#include <arpa/inet.h>
#include <netinet/in.h>
#include <sys/socket.h>
#include <unistd.h>
typedef int peer_fd;
typedef socklen_t peer_len;
#define peer_close close
#define PEER_INVALID (-1)
#endif
#include <assert.h>
#include <stdint.h>
#include <string.h>

static void peer_init(void) {
#ifdef _WIN32
    WSADATA data;
    assert(WSAStartup(MAKEWORD(2, 2), &data) == 0);
#endif
}

static void peer_finish(void) {
#ifdef _WIN32
    assert(WSACleanup() == 0);
#endif
}

static peer_fd peer_open(int type, uint16_t *port) {
    struct sockaddr_in addr;
    peer_len size = sizeof(addr);
    memset(&addr, 0, sizeof(addr));
    addr.sin_family = AF_INET;
    addr.sin_addr.s_addr = htonl(INADDR_LOOPBACK);
    peer_fd fd = socket(AF_INET, type, 0);
    assert(fd != PEER_INVALID);
    assert(bind(fd, (struct sockaddr *)&addr, sizeof(addr)) == 0);
    assert(getsockname(fd, (struct sockaddr *)&addr, &size) == 0);
    *port = ntohs(addr.sin_port);
    if (type == SOCK_STREAM) assert(listen(fd, 1) == 0);
    return fd;
}

static void peer_reply(peer_fd fd, int type) {
    struct sockaddr_in from;
    peer_len size = sizeof(from);
    char request;
    if (type == SOCK_STREAM) {
        peer_fd connection = accept(fd, NULL, NULL);
        assert(connection != PEER_INVALID);
        assert(recv(connection, &request, 1, 0) == 1 && request == 'Q');
        assert(send(connection, "R", 1, 0) == 1);
        peer_close(connection);
    } else {
        assert(recvfrom(fd, &request, 1, 0, (struct sockaddr *)&from, &size) == 1 && request == 'Q');
        assert(sendto(fd, "R", 1, 0, (struct sockaddr *)&from, size) == 1);
    }
}
