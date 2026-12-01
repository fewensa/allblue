#include "common.h"
#include <errno.h>
#ifdef _WIN32
#include <windows.h>
#include <io.h>
#else
#include <sys/file.h>
#endif

// The caller owns an open file descriptor. Closing it also drops the OS lock.
napi_value lock_file(napi_env env, napi_callback_info info) {
    napi_value arg, result;
    int64_t fd;
    if (!get_args(env, info, 1, &arg, NULL) || !number(env, arg, 0, INT32_MAX, &fd)) return NULL;
    bool ok;
#ifdef _WIN32
    OVERLAPPED offset = {0};
    HANDLE file = (HANDLE)_get_osfhandle((int)fd);
    ok = LockFileEx(file, LOCKFILE_EXCLUSIVE_LOCK | LOCKFILE_FAIL_IMMEDIATELY, 0, 1, 0, &offset);
    if (!ok && GetLastError() != ERROR_LOCK_VIOLATION) return fail(env, "Cache lock failed");
#else
    ok = flock((int)fd, LOCK_EX | LOCK_NB) == 0;
    if (!ok && errno != EWOULDBLOCK && errno != EINTR) return fail(env, "Cache lock failed");
#endif
    napi_get_boolean(env, ok, &result);
    return result;
}
