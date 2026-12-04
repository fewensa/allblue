using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Hid.Interop;
using Xunit;

namespace AllBlue.Hid.Tests;

internal sealed unsafe class Loopback
{
    internal ALLBlueHidDevice Device { get; }
    private nint sink;
    private byte featureId;
    private readonly byte[] feature = new byte[256];
    private int featureLength;
    internal int Destroyed;
    internal bool ShortWrite, FailWrite;
    internal ManualResetEventSlim? Entered, Resume;
    internal int OutputCalls;

    internal Loopback()
    {
        var ctx = GCHandle.Alloc(this);
        var table = new HidDriver { Size = (uint)sizeof(HidDriver), Context = GCHandle.ToIntPtr(ctx),
            Bind = &Bind, Write = &Write, Send = &Send, Get = &Get, Destroy = &Destroy };
        Errors.Check(Native.OpenCustom(&table, out var device));
        Device = new(device);
    }
    private static Loopback Self(nint ctx) => (Loopback)GCHandle.FromIntPtr(ctx).Target!;
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Bind(nint ctx, nint sink) => Self(ctx).sink = sink;
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Write(nint ctx, byte id, byte* bytes, nuint n, nuint* written)
    {
        var self = Self(ctx);
        Interlocked.Increment(ref self.OutputCalls);
        self.Entered?.Set();
        if (self.Resume is { } resume && !resume.Wait(TimeSpan.FromSeconds(5))) return -4;
        if (self.FailWrite) { *written = n > 0 ? 1u : 0u; return -9; }
        *written = self.ShortWrite && n > 0 ? n - 1 : n;
        return Native.Push(self.sink, id, bytes, *written);
    }
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Send(nint ctx, byte id, byte* bytes, nuint n)
    {
        var self = Self(ctx);
        self.featureId = id;
        if (n > (nuint)self.feature.Length) return -6;
        self.featureLength = (int)n;
        new ReadOnlySpan<byte>(bytes, (int)n).CopyTo(self.feature);
        return 0;
    }
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Get(nint ctx, byte id, byte* bytes, nuint n, nuint* written)
    {
        var self = Self(ctx);
        if (self.featureId != id || n < (nuint)self.featureLength) return -1;
        self.feature.AsSpan(0, self.featureLength).CopyTo(new Span<byte>(bytes, (int)n));
        *written = (nuint)self.featureLength;
        return 0;
    }
    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Destroy(nint ctx)
    {
        var self = Self(ctx);
        Native.FreeSink(self.sink);
        self.Destroyed++;
        GCHandle.FromIntPtr(ctx).Free();
    }
}

public partial class HidTests
{
    [Fact]
    public async Task ClearDiscardsQueuedInput()
    {
        await using var device = new Loopback().Device;
        await device.WriteOutputReportAsync(1, new byte[] { 1 });
        device.ClearReadBuffer();
        await device.WriteOutputReportAsync(2, new byte[] { 2 });
        var report = await device.ReadInputReportAsync(1, TimeSpan.Zero);
        Assert.Equal((byte)2, report.ReportId);
    }

    [Theory]
    [InlineData(0, 0)]
    [InlineData(0, 8)]
    [InlineData(2, 128)]
    public async Task ReportIdIsSeparateFromPayload(byte id, int length)
    {
        var loop = new Loopback();
        await using var device = loop.Device;
        using var ct = new CancellationTokenSource(TimeSpan.FromSeconds(5));
        await using var reports = device.WatchInputReportsAsync(ct.Token).GetAsyncEnumerator();
        var next = reports.MoveNextAsync();
        byte[] payload = Enumerable.Range(0, length).Select(x => (byte)(255 - x)).ToArray();
        GC.Collect(2, GCCollectionMode.Forced, true, true);
        await device.WriteOutputReportAsync(id, payload, ct.Token);
        Assert.True(await next);
        Assert.Equal(id, reports.Current.ReportId);
        Assert.Equal(payload, reports.Current.Data);
        var report = await device.ReadInputReportAsync(length, TimeSpan.FromSeconds(1), ct.Token);
        Assert.Equal(id, report.ReportId);
        Assert.Equal(payload, report.Data);
        await device.SendFeatureReportAsync(id, payload, ct.Token);
        Assert.Equal(payload, await device.GetFeatureReportAsync(id, length, ct.Token));
        device.Close();
        Assert.Equal(1, loop.Destroyed);
    }

    [Fact]
    public async Task SnapshotAndDiscoveryUseHidOnly()
    {
        Assert.Empty(ALLBlueHidDevice.Devices(_ => false));
        var error = await Assert.ThrowsAsync<ALLBlueHidException>(() =>
            ALLBlueHidDevice.OpenAsync("allblue-missing-device").AsTask());
        Assert.Equal(-2, error.Status);
        using var ct = new CancellationTokenSource(100);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(async () =>
        {
            await foreach (var _ in ALLBlueHidDevice.DiscoverAsync(_ => false, ct.Token)) { }
        });
    }

    [Fact]
    public async Task CancellationWakesRead()
    {
        var loop = new Loopback();
        await using var device = loop.Device;
        using var ct = new CancellationTokenSource(100);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() =>
            device.ReadInputReportAsync(4, Timeout.InfiniteTimeSpan, ct.Token).AsTask().WaitAsync(TimeSpan.FromSeconds(3)));
    }
}
