/*
 * clipfloat_trigger.c — Ultra-fast (<1 ms) Unix socket trigger for ClipFloat.
 *
 * Commands:
 *   toggle      — Toggle popup at mouse cursor
 *   show        — Show popup at mouse cursor
 *   dump        — Open Dump Everything drawer
 *   quick-dump  — Instantly dump & paste everything into active window (no popup!)
 *   status      — Print daemon status
 *   stop        — Stop daemon
 */

#define _POSIX_C_SOURCE 200809L

#include <errno.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/socket.h>
#include <sys/time.h>
#include <sys/un.h>
#include <sys/wait.h>
#include <unistd.h>

static void build_socket_path(char *buf, size_t len) {
    const char *runtime = getenv("XDG_RUNTIME_DIR");
    if (runtime && runtime[0] != '\0' && access(runtime, W_OK) == 0) {
        snprintf(buf, len, "%s/clipfloat.sock", runtime);
    } else {
        snprintf(buf, len, "/tmp/clipfloat-%u.sock", (unsigned int)getuid());
    }
}

static int send_command(const char *sock_path, const char *cmd, char *reply, size_t reply_len) {
    int fd = socket(AF_UNIX, SOCK_STREAM, 0);
    if (fd < 0)
        return -1;

    struct timeval tv;
    tv.tv_sec = 0;
    tv.tv_usec = 350000; /* 350 ms */
    setsockopt(fd, SOL_SOCKET, SO_RCVTIMEO, &tv, sizeof(tv));
    setsockopt(fd, SOL_SOCKET, SO_SNDTIMEO, &tv, sizeof(tv));

    struct sockaddr_un addr;
    memset(&addr, 0, sizeof(addr));
    addr.sun_family = AF_UNIX;
    if (strlen(sock_path) >= sizeof(addr.sun_path)) {
        close(fd);
        return -1;
    }
    strncpy(addr.sun_path, sock_path, sizeof(addr.sun_path) - 1);

    if (connect(fd, (struct sockaddr *)&addr, sizeof(addr)) < 0) {
        close(fd);
        return -1;
    }

    char msg[128];
    int n = snprintf(msg, sizeof(msg), "%s\n", cmd);
    if (n <= 0 || write(fd, msg, (size_t)n) < 0) {
        close(fd);
        return -1;
    }

    ssize_t r = read(fd, reply, reply_len - 1);
    close(fd);
    if (r > 0) {
        reply[r] = '\0';
        return 0;
    }
    reply[0] = '\0';
    return 0;
}

static void spawn_daemon(const char *cmd) {
    const char *home = getenv("HOME");
    char bin_path[512];
    if (home && home[0] != '\0') {
        snprintf(bin_path, sizeof(bin_path), "%s/.local/bin/clipfloat", home);
    } else {
        snprintf(bin_path, sizeof(bin_path), "clipfloat");
    }

    pid_t pid = fork();
    if (pid < 0)
        return;
    if (pid == 0) {
        setsid();
        /* Double-fork so daemon is reparented to init (no zombie, detached from WM runner) */
        pid_t pid2 = fork();
        if (pid2 != 0)
            _exit(0);
        int devnull = open("/dev/null", O_RDWR);
        if (devnull >= 0) {
            dup2(devnull, STDIN_FILENO);
            dup2(devnull, STDOUT_FILENO);
            dup2(devnull, STDERR_FILENO);
            if (devnull > STDERR_FILENO)
                close(devnull);
        }
        const char *flag = "--show";
        if (strcmp(cmd, "dump") == 0)
            flag = "--show-dump";
        else if (strcmp(cmd, "quick-dump") == 0)
            flag = "--quick-dump";
        execl(bin_path, "clipfloat", "--daemon", flag, (char *)NULL);
        execlp("clipfloat", "clipfloat", "--daemon", flag, (char *)NULL);
        _exit(127);
    }
    waitpid(pid, NULL, 0);
}

int main(int argc, char **argv) {
    const char *cmd = (argc >= 2 && argv[1][0] != '\0') ? argv[1] : "toggle";
    char sock_path[256];
    char reply[256];

    build_socket_path(sock_path, sizeof(sock_path));

    if (send_command(sock_path, cmd, reply, sizeof(reply)) == 0) {
        if (strcmp(cmd, "status") == 0 && reply[0] != '\0') {
            fputs(reply, stdout);
        }
        return 0;
    }

    if (strcmp(cmd, "toggle") == 0 || strcmp(cmd, "show") == 0 ||
        strcmp(cmd, "dump") == 0 || strcmp(cmd, "quick-dump") == 0) {
        spawn_daemon(cmd);
        return 0;
    }

    if (strcmp(cmd, "status") == 0) {
        puts("stopped");
        return 1;
    }

    return 1;
}
