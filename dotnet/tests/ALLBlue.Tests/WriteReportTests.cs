using System.Net;
using System.Net.Sockets;
using AllBlue.Endpoints;
using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class WriteReportTests
{
    [Fact]
    public async Task DatagramReportsSubmissionOnceAndPreservesCallbackErrors()
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(5));
        using var peer = new UdpClient(new IPEndPoint(IPAddress.Loopback, 0));
        ushort port = (ushort)((IPEndPoint)peer.Client.LocalEndPoint!).Port;
        await using var channel = await ALLBlue.OpenAsync(new UdpEndpoint("127.0.0.1", port, MaxDatagramSize: 4));
        int calls = 0;
        var oversized = channel.WriteReport(new byte[5], () => calls++);
        Assert.Equal(WriteOutcome.Failure, oversized.Outcome);
        Assert.Equal(ErrorCode.PacketTooBig, oversized.Error);
        Assert.Equal((nuint)5, oversized.UnsubmittedBytes);
        Assert.Equal(0, calls);
        var exception = new InvalidOperationException();
        var report = channel.WriteReport("OK"u8, () => { calls++; throw exception; });
        Assert.Equal(WriteOutcome.Success, report.Outcome);
        Assert.Equal(WriteConfirmation.OsAccepted, report.Confirmation);
        Assert.True(report.ObservesSubmission);
        Assert.Equal((nuint)2, report.ConfirmedBytes);
        Assert.Equal((nuint)0, report.SubmittedUnknownBytes);
        Assert.Equal((nuint)0, report.UnsubmittedBytes);
        Assert.Same(exception, report.CallbackError);
        Assert.Equal(1, calls);
        Assert.Equal("OK"u8.ToArray(), (await peer.ReceiveAsync(limit.Token)).Buffer);
    }

    [Fact]
    public async Task CancelBlockedTcpWritePreservesPrefixAndLaterWrites()
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        using var listener = new TcpListener(IPAddress.Loopback, 0);
        listener.Server.ReceiveBufferSize = 4096;
        listener.Start();
        await using var channel = await ALLBlue.OpenAsync(new TcpEndpoint("127.0.0.1",
            (ushort)((IPEndPoint)listener.LocalEndpoint).Port) { SendBufferSize = 4096 });
        using var peer = await listener.AcceptTcpClientAsync(limit.Token);
        byte[] payload = new byte[4 * 1024 * 1024];
        int submitted = 0;
        var active = Task.Run(() => channel.WriteReport(payload, () => submitted++));
        var input = peer.GetStream();
        var first = new byte[1];
        await input.ReadExactlyAsync(first, limit.Token);
        channel.CancelWrites();
        var report = await active.WaitAsync(limit.Token);
        Assert.Equal(WriteOutcome.Cancelled, report.Outcome);
        Assert.Equal(ErrorCode.Cancelled, report.Error);
        Assert.InRange(report.ConfirmedBytes, (nuint)1, (nuint)payload.Length - 1);
        Assert.Equal((nuint)payload.Length - report.ConfirmedBytes, report.UnsubmittedBytes);
        Assert.Equal((nuint)0, report.SubmittedUnknownBytes);
        Assert.Equal(0, submitted);
        var prefix = new byte[checked((int)report.ConfirmedBytes) - 1];
        await input.ReadExactlyAsync(prefix, limit.Token);
        Assert.Equal(WriteOutcome.Success, channel.WriteReport("X"u8).Outcome);
        await input.ReadExactlyAsync(first, limit.Token);
        Assert.Equal((byte)'X', first[0]);
    }

    [Fact]
    public void LegacyDriverPreservesUnobservableSubmission()
    {
        using var driver = new Loopback();
        int calls = 0;
        var result = driver.Channel.WriteReport("ok"u8, () => calls++);
        Assert.False(result.ObservesSubmission);
        Assert.Equal(0, calls);
        Assert.Equal(WriteConfirmation.DriverAccepted, result.Confirmation);
    }
}
