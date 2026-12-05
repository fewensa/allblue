using System.Net;
using System.Net.Sockets;
using System.Runtime.InteropServices;
using AllBlue.Endpoints;
using Xunit;

namespace AllBlue.Tests;

public class AccessTests
{
    [Fact]
    public async Task LocalNetworkAccessOutsideAnAppHost()
    {
        var request = AccessRequest.LocalNetwork();
        using var passive = await ALLBlue.AccessStatusAsync(request);
        using var requested = await ALLBlue.RequestAccessAsync(request);
        Assert.Equal(new AccessResult(AccessStatus.Unsupported), passive);
        Assert.Equal(new AccessResult(AccessStatus.Unsupported), requested);
    }

    [Fact]
    public async Task ReadinessAndExactNoninteractiveOpen()
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(4));
        using var peer = new TcpListener(IPAddress.Loopback, 0);
        peer.Start();
        var endpoint = new TcpEndpoint("127.0.0.1", (ushort)((IPEndPoint)peer.LocalEndpoint).Port) {
            ReadBufferCapacity = 32
        };
        var request = AccessRequest.Open(endpoint);
        Assert.Equal(new AccessResult(AccessStatus.Ready, endpoint), await ALLBlue.AccessStatusAsync(request, ct: limit.Token));
        var prepared = await ALLBlue.RequestAccessAsync(request, ct: limit.Token);
        Assert.Equal(new AccessResult(AccessStatus.Ready, endpoint), prepared);
        await using var channel = await ALLBlue.OpenAsync(prepared.Endpoint!, new OpenOptions(Interactive: false), limit.Token);
        using var connected = await peer.AcceptTcpClientAsync(limit.Token);
        await channel.WriteAsync(new byte[] { 0x41 }, limit.Token);
        var bytes = new byte[1];
        await connected.GetStream().ReadExactlyAsync(bytes, limit.Token);
        Assert.Equal((byte)0x41, bytes[0]);
        Assert.Equal(new AccessResult(AccessStatus.Unsupported),
            await ALLBlue.RequestAccessAsync(AccessRequest.Select(endpoint), ct: limit.Token));
    }

    [Fact]
    public async Task PreCancelledRequestReportsOutcome()
    {
        using var canceled = new CancellationTokenSource();
        canceled.Cancel();
        var result = await ALLBlue.RequestAccessAsync(AccessRequest.Discover(Transport.Net), ct: canceled.Token);
        Assert.Equal(new AccessResult(AccessStatus.Cancelled), result);
    }

    [Fact]
    public void AccessOwnsPreparedDescriptor()
    {
        if (!OperatingSystem.IsLinux()) return;
        using var source = File.OpenHandle("/dev/null");
        var endpoint = new UsbEndpoint(0x1209, 1, AndroidFd: source.DangerousGetHandle().ToInt32()) {
            DeviceId = "captured-attachment"
        };
        using var result = ALLBlue.RequestAccess(AccessRequest.Open(endpoint));
        Assert.Equal(AccessStatus.Ready, result.Status);
        var target = Assert.IsType<UsbEndpoint>(result.Endpoint);
        Assert.Equal(endpoint.DeviceId, target.DeviceId);
        Assert.NotEqual(endpoint.AndroidFd, target.AndroidFd);
        source.Dispose();
        Assert.Equal(1, GetDescriptorFlags(target.AndroidFd, 1)); // F_GETFD and FD_CLOEXEC.
        result.Dispose();
        Assert.Equal(-1, GetDescriptorFlags(target.AndroidFd, 1));
    }

    [DllImport("libc", EntryPoint = "fcntl")]
    private static extern int GetDescriptorFlags(int fd, int command);
}
