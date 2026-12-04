using AllBlue.Endpoints;
using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class CustomEndpointTests
{
    private class Driver : ICustomDriver
    {
        internal CustomSink? Sink;
        internal int Attaches, Detaches, Closes;
        internal bool FailAttach, FailSecondPacket;
        internal Action? OnAttach;
        internal ManualResetEventSlim? BlockWrite;
        public DriverFraming Framing { get; init; }
        public WriteConfirmation Confirmation => WriteConfirmation.PeerAcknowledged;
        public bool ObservesSubmission => true;
        public nuint MaxPacketSize => 3;
        public void Attach(CustomSink sink)
        {
            Attaches++;
            Sink = sink;
            OnAttach?.Invoke();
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

    private sealed class VendorGatt : Driver, ICustomGattDriver
    {
        internal volatile uint Payload = 20;
        internal int Reads;
        public bool ObservesMtu { get; init; }
        public BleProfileInfo GetProfileInfo() => new("ff00", "ff02", "ff01", "ff03", false, WriteMode.IvtFf03);
        public int ReadCharacteristic(string characteristic, string? service, TimeSpan timeout, Span<byte> buffer)
        {
            if (service != null && !service.StartsWith("0000ff00-")) throw new ALLBlueException(ErrorCode.NotFound, "service");
            if (!characteristic.StartsWith("0000ff01-")) throw new ALLBlueException(ErrorCode.NotFound, "characteristic");
            if (timeout != TimeSpan.FromMilliseconds(250)) throw new TimeoutException();
            Reads++;
            buffer.Fill(0xAB);
            return buffer.Length;
        }
        public BleMtu GetMtu(uint? peer) => new(null, Payload, peer, Payload);
    }

    [Fact]
    public async Task VendorGattSuppliesTypedCapabilitiesUntilClose()
    {
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(5));
        var driver = new VendorGatt { ObservesMtu = true };
        await using var ch = await ALLBlue.OpenAsync(new CustomEndpoint(driver), limit.Token);
        var ble = Assert.IsType<BleChannel>(ch.Ble);
        var profile = await ble.GetProfileInfoAsync();
        Assert.StartsWith("0000ff02-", profile.WriteUuid);
        Assert.Equal(WriteMode.IvtFf03, profile.WriteMode);
        byte[] response = await ble.ReadCharacteristicAsync("ff01", timeout: TimeSpan.FromMilliseconds(250));
        Assert.Equal(512, response.Length);
        Assert.Equal(0xAB, response[511]);
        Assert.Equal(1, driver.Reads);
        var error = await Assert.ThrowsAsync<ALLBlueException>(() => ble.ReadCharacteristicAsync("ff01", "ffff").AsTask());
        Assert.Equal(ErrorCode.NotFound, error.Code);
        await using var changes = ble.WatchMtuAsync(limit.Token).GetAsyncEnumerator();
        Assert.True(await changes.MoveNextAsync());
        Assert.Equal(20u, changes.Current.EffectivePayload);
        driver.Payload = 100;
        Assert.True(await changes.MoveNextAsync());
        Assert.Equal(100u, changes.Current.EffectivePayload);
        Assert.Null(changes.Current.AttMtu);
        ch.Close();
        Assert.Equal(0, driver.Closes);
        await changes.DisposeAsync();
        await Assert.ThrowsAsync<ObjectDisposedException>(() => ble.GetMtuAsync().AsTask());
    }

    [Fact]
    public async Task VendorGattMayHaveSnapshotWithoutObservableChanges()
    {
        await using var ch = await ALLBlue.OpenAsync(new CustomEndpoint(new VendorGatt()));
        Assert.Equal(20u, (await ch.Ble!.GetMtuAsync()).EffectivePayload);
        await using var it = ch.Ble.WatchMtuAsync().GetAsyncEnumerator();
        var error = await Assert.ThrowsAsync<ALLBlueException>(() => it.MoveNextAsync().AsTask());
        Assert.Equal(ErrorCode.Unsupported, error.Code);
    }

    [Theory]
    [InlineData(DriverOwnership.Borrowed)]
    [InlineData(DriverOwnership.Transferred)]
    public async Task PublicOpenDetachesAndHonorsConnectionOwnership(DriverOwnership ownership)
    {
        var driver = new Driver();
        var endpoint = new CustomEndpoint(driver, ownership);
        await using var ch = await ALLBlue.OpenAsync(endpoint);
        Assert.Null(ch.Ble);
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
        var retry = new OpenRetry(4, TimeSpan.Zero, TimeSpan.FromSeconds(3));
        var ex = Assert.Throws<ALLBlueException>(() => ALLBlue.Open(new CustomEndpoint(driver, ownership), retry));
        Assert.Equal(ErrorCode.Busy, ex.Code);
        Assert.Null(driver.Sink);
        Assert.Equal((1, 1, ownership == DriverOwnership.Transferred ? 1 : 0),
            (driver.Attaches, driver.Detaches, driver.Closes));
    }

    [Theory]
    [InlineData(DriverOwnership.Borrowed)]
    [InlineData(DriverOwnership.Transferred)]
    public async Task CancelDuringCustomAttachDisposesLateChannel(DriverOwnership ownership)
    {
        using var stop = new CancellationTokenSource();
        var driver = new Driver { OnAttach = stop.Cancel };
        var endpoint = new CustomEndpoint(driver, ownership);
        var options = new OpenOptions(Retry: new OpenRetry(4, TimeSpan.Zero, TimeSpan.FromSeconds(3)));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => ALLBlue.OpenAsync(endpoint, options, stop.Token).AsTask());
        Assert.Null(driver.Sink);
        Assert.Equal((1, 1, ownership == DriverOwnership.Transferred ? 1 : 0),
            (driver.Attaches, driver.Detaches, driver.Closes));
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => ALLBlue.OpenAsync(endpoint, options, stop.Token).AsTask());
        Assert.Equal(1, driver.Attaches);
    }

    [Theory]
    [InlineData(DriverOwnership.Borrowed)]
    [InlineData(DriverOwnership.Transferred)]
    public void ExpiredCustomAttachDisposesLateChannel(DriverOwnership ownership)
    {
        var driver = new Driver { OnAttach = () => Thread.Sleep(150) };
        var retry = new OpenRetry(3, TimeSpan.Zero, TimeSpan.FromMilliseconds(100));
        Assert.Throws<ALLBlueTimeoutException>(() => ALLBlue.Open(new CustomEndpoint(driver, ownership), retry));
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
