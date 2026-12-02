"""Sample current resources rather than process lifetime high-water marks."""

import ctypes
from ctypes import wintypes
import os
from pathlib import Path
import platform
import subprocess


def process_resources():
    system = platform.system()
    if system == "Linux":
        resident_pages = int(Path("/proc/self/statm").read_text().split()[1])
        return len(os.listdir("/proc/self/fd")), resident_pages * os.sysconf("SC_PAGE_SIZE") // 1024
    if system == "Darwin":
        return darwin_resources()
    if system == "Windows":
        return windows_resources()
    raise RuntimeError(f"resource sampling unavailable on {system}; use a platform adapter")


def darwin_resources():
    proc_pidinfo = ctypes.CDLL("/usr/lib/libproc.dylib").proc_pidinfo
    proc_pidinfo.argtypes = (
        ctypes.c_int, ctypes.c_int, ctypes.c_uint64, ctypes.c_void_p, ctypes.c_int,
    )
    proc_pidinfo.restype = ctypes.c_int
    pid = os.getpid()
    list_fds = 1  # PROC_PIDLISTFDS
    needed = proc_pidinfo(pid, list_fds, 0, None, 0)
    if needed <= 0:
        raise OSError("proc_pidinfo could not size the descriptor list")
    buf = ctypes.create_string_buffer(needed * 2)
    used = proc_pidinfo(pid, list_fds, 0, buf, len(buf))
    if not 0 < used < len(buf):
        raise OSError("proc_pidinfo could not read the descriptor list")
    rss = subprocess.check_output(["ps", "-o", "rss=", "-p", str(pid)], text=True, timeout=5)
    return used // 8, int(rss)  # struct proc_fdinfo is two 32-bit fields.


def windows_resources():
    class MemoryCounters(ctypes.Structure):
        _fields_ = [
            ("size", wintypes.DWORD),
            ("page_faults", wintypes.DWORD),
            ("peak_working_set", ctypes.c_size_t),
            ("working_set", ctypes.c_size_t),
            ("peak_paged_pool", ctypes.c_size_t),
            ("paged_pool", ctypes.c_size_t),
            ("peak_nonpaged_pool", ctypes.c_size_t),
            ("nonpaged_pool", ctypes.c_size_t),
            ("pagefile", ctypes.c_size_t),
            ("peak_pagefile", ctypes.c_size_t),
        ]

    kernel = ctypes.WinDLL("kernel32", use_last_error=True)
    psapi = ctypes.WinDLL("psapi", use_last_error=True)
    kernel.GetCurrentProcess.restype = wintypes.HANDLE
    kernel.GetProcessHandleCount.argtypes = wintypes.HANDLE, ctypes.POINTER(wintypes.DWORD)
    psapi.GetProcessMemoryInfo.argtypes = (
        wintypes.HANDLE, ctypes.POINTER(MemoryCounters), wintypes.DWORD,
    )
    proc = kernel.GetCurrentProcess()
    handles = wintypes.DWORD()
    counters = MemoryCounters()
    counters.size = ctypes.sizeof(counters)
    if not kernel.GetProcessHandleCount(proc, ctypes.byref(handles)):
        raise ctypes.WinError(ctypes.get_last_error())
    if not psapi.GetProcessMemoryInfo(proc, ctypes.byref(counters), counters.size):
        raise ctypes.WinError(ctypes.get_last_error())
    return handles.value, counters.working_set // 1024
