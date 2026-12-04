using AllBlue.Endpoints;
using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class CustomEndpointTests
{
    private sealed class Driver : ICustomDriver
    {
        internal CustomSink? Sink;
        internal int Attaches, Detaches, Closes;
        internal bool FailAttach, FailSecondPacket;
        internal ManualResetEventSlim? BlockWrite;
        public DriverFraming Framing { get; init; }
        public WriteConfirmation Confirmation => WriteConfirmation.PeerAcknowledged;
        public bool ObservesSubmission => true;
        public nuint MaxPacketSize => 3;
        public void Attach(CustomSink sink)
        {
            Attaches++;
            Sink = sink;
            if (FailAttach) throw new ALLBlueException(ErrorCode.Busy, "Attach fixture failure");
        }
        public void Detach(CustomSink sink) { Assert.Same(Sink, sink); Sink = null; Detaches++; }
        public void Close() => Closes++;
        public DriverWriteResult WritePacket(ReadOnlySpan<byte> bytes, CustomWriteContext write)
        {
            if (write.IsCancellationRequested) return new(0, ErrorCode.Cancelled);
            if (BlockWrite is { } entered)
            {
                entered.Set();
                var deadline = System.Diagnostics.Stopwatch.StartNew();
                while (!write.IsCancellationRequested && deadline.Elapsed < TimeSpan.FromSeconds(3)) Thread.Yield();
                return new(0, write.IsCancellationRequested ? ErrorCode.Cancelled : ErrorCode.Timeout);
            }
            write.Submitted();
            if (FailSecondPacket && bytes[0] == 4) return new(1, ErrorCode.Io, true);
            Sink!.PushData(bytes);
            return new((nuint)bytes.Length);
        }
    }

    [Theory]
    [InlineData(DriverOwnership.Borrowed)]
    [InlineData(DriverOwnership.Transferred)]
    public async Task PublicOpenDetachesAndHonorsConnectionOwnership(DriverOwnership ownership)
    {
        var driver = new Driver();
        var endpoint = new CustomEndpoint(driver, ownership);
        await using var ch = await ALLBlue.OpenAsync(endpoint);
        var first = driver.Sink!;
        int submitted = 0;
        var report = ch.WriteReport(new byte[] { 1, 2, 3, 4 }, () => submitted++);
        Assert.Equal(WriteOutcome.Success, report.Outcome);
        Assert.Equal(WriteConfirmation.PeerAcknowledged, report.Confirmation);
        Assert.Equal(1, submitted);
        Assert.Equal(new byte[] { 1, 2, 3, 4 }, ch.ReadExact(4, TimeSpan.FromSeconds(1)));
        first.Disconnect(DisconnectKind.NetworkLost);
        ch.Close();
        ch.Close();
        Assert.Equal(DisconnectKind.NetworkLost, ch.DisconnectReason?.Kind);
        Assert.Equal(1, driver.Detaches);
        Assert.Equal(ownership == DriverOwnership.Transferred ? 1 : 0, driver.Closes);

        await using var next = await ALLBlue.OpenAsync(new CustomEndpoint(driver));
        first.PushData([9]);
        first.NotifyWriteReady();
        first.Disconnect(DisconnectKind.Unknown);
        Assert.Empty(next.TryRead());
        Assert.Null(next.DisconnectReason);
        driver.Sink!.PushData([7]);
        Assert.Equal(new byte[] { 7 }, next.TryRead());
    }

    [Theory]
    [InlineData(DriverOwnership.Borrowed)]
    [InlineData(DriverOwnership.Transferred)]
    public void PartialAttachDetachesAndClosesOnlyTransferredDriver(DriverOwnership ownership)
    {
        var driver = new Driver { FailAttach = true };
        var ex = Assert.Throws<ALLBlueException>(() => ALLBlue.Open(new CustomEndpoint(driver, ownership)));
        Assert.Equal(ErrorCode.Busy, ex.Code);
        Assert.Null(driver.Sink);
        Assert.Equal((1, 1, ownership == DriverOwnership.Transferred ? 1 : 0),
            (driver.Attaches, driver.Detaches, driver.Closes));
    }

    [Fact]
    public async Task DatagramFramesRemainWholeAndSeparate()
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(3));
        var driver = new Driver { Framing = DriverFraming.Datagram };
        await using var ch = await ALLBlue.OpenAsync(new CustomEndpoint(driver), limit.Token);
        await using var packets = ch.WatchPacketsAsync(limit.Token).GetAsyncEnumerator();
        var first = packets.MoveNextAsync();
        driver.Sink!.PushData([1, 2]);
        driver.Sink.PushData([3]);
        Assert.True(await first);
        Assert.Equal(new byte[] { 1, 2 }, packets.Current.Data.ToArray());
        Assert.True(await packets.MoveNextAsync());
        Assert.Equal(new byte[] { 3 }, packets.Current.Data.ToArray());
        var failed = ch.WriteReport(new byte[4]);
        Assert.Equal(ErrorCode.PacketTooBig, failed.Error);
        Assert.Equal((nuint)4, failed.UnsubmittedBytes);
    }

    [Fact]
    public async Task DriverCanCancelItsActiveOperationAndContinue()
    {
        using var entered = new ManualResetEventSlim();
        var driver = new Driver { BlockWrite = entered };
        using var ch = ALLBlue.Open(new CustomEndpoint(driver));
        var active = Task.Run(() => ch.WriteReport(new byte[] { 1, 2, 3 }));
        Assert.True(entered.Wait(TimeSpan.FromSeconds(3)));
        ch.CancelWrites();
        Assert.Equal(WriteOutcome.Cancelled, (await active).Outcome);
        driver.BlockWrite = null;
        Assert.Equal(WriteOutcome.Success, ch.WriteReport(new byte[] { 7 }).Outcome);
    }

    [Fact]
    public void InvalidOwnershipFailsBeforeAttach()
    {
        var driver = new Driver();
        var ex = Assert.Throws<ALLBlueException>(() => ALLBlue.Open(new CustomEndpoint(driver, (DriverOwnership)99)));
        Assert.Equal(ErrorCode.InvalidArgument, ex.Code);
        Assert.Equal((0, 0, 0), (driver.Attaches, driver.Detaches, driver.Closes));
    }

    [Fact]
    public void FailedPacketRetainsKnownPrefixAndUncertainRemainder()
    {
        var driver = new Driver { FailSecondPacket = true };
        using var ch = ALLBlue.Open(new CustomEndpoint(driver));
        var report = ch.WriteReport(new byte[] { 1, 2, 3, 4, 5, 6, 7 });
        Assert.Equal(ErrorCode.Io, report.Error);
        Assert.Equal((nuint)4, report.ConfirmedBytes);
        Assert.Equal((nuint)2, report.SubmittedUnknownBytes);
        Assert.Equal((nuint)1, report.UnsubmittedBytes);
    }
}
