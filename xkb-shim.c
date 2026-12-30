#define _GNU_SOURCE
#include <dlfcn.h>
#include <string.h>
#include <stdlib.h>
#include <stdio.h>
#include <stddef.h>
static int (*real_execve)(const char*, char *const[], char *const[]) = NULL;
int execve(const char *path, char *const argv[], char *const envp[]) {
    if (!real_execve) real_execve = dlsym(RTLD_NEXT, "execve");
    if (path && strcmp(path, "/usr/bin/xkbcomp") == 0) {
        const char *s = getenv("SYSROOT_BIN"); 
        if (s) { char buf[1024]; snprintf(buf, sizeof buf, "%s/xkbcomp", s); return real_execve(buf, argv, envp); }
    }
    return real_execve(path, argv, envp);
}
