using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;
using AllBlue.Endpoints;
using Xunit;

namespace AllBlue.Tests;

public partial class SerialTests
{
    [LibraryImport("libc", SetLastError = true)]
    private static partial int posix_openpt(int flags);
    [LibraryImport("libc")] private static partial int grantpt(int fd);
    [LibraryImport("libc")] private static partial int unlockpt(int fd);
    [LibraryImport("libc")] private static partial int ptsname_r(int fd, byte[] name, nuint len);

    [Fact]
    public async Task LinuxPtyExchangesBinaryFrames()
    {
        if (!OperatingSystem.IsLinux()) return;
        int fd = posix_openpt(2 | 256);
        Assert.True(fd >= 0);
        using var owner = new SafeFileHandle(fd, true);
        Assert.Equal(0, grantpt(fd));
        Assert.Equal(0, unlockpt(fd));
        var name = new byte[256];
        Assert.Equal(0, ptsname_r(fd, name, (nuint)name.Length));
        string path = System.Text.Encoding.UTF8.GetString(name, 0, Array.IndexOf(name, (byte)0));
        using var master = new FileStream(owner, FileAccess.ReadWrite, 1, false);
        await using var port = await ALLBlue.OpenAsync(new SerialEndpoint(path));
        byte[] payload = [0, 13, 10, 255];
        master.Write(payload);
        Assert.Equal(payload, await port.ReadExactAsync(payload.Length, TimeSpan.FromSeconds(2)));
        await port.WriteAsync(payload);
        byte[] output = new byte[4];
        await master.ReadExactlyAsync(output).AsTask().WaitAsync(TimeSpan.FromSeconds(2));
        Assert.Equal(payload, output);
    }
}
