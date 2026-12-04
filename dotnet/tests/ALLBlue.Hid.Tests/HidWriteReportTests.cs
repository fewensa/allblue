using System.Buffers;
using Xunit;

namespace AllBlue.Hid.Tests;

public class HidWriteReportTests
{
    [Theory]
    [InlineData(0, 0)]
    [InlineData(254, 3)]
    public async Task IdStaysSeparateAndOpaqueDriverDoesNotSignalSubmission(byte id, int length)
    {
        var driver = new Loopback();
        using var device = driver.Device;
        byte[] payload = new byte[length];
        int callbacks = 0;
        var report = device.WriteReport(id, payload, () => callbacks++);
        Assert.Equal(HidWriteOutcome.Success, report.Outcome);
        Assert.Equal(HidWriteConfirmation.DriverAccepted, report.Confirmation);
        Assert.Equal((nuint)length, report.ConfirmedBytes);
        Assert.Equal((nuint)0, report.UnsubmittedBytes);
        Assert.Equal((nuint)0, report.SubmittedUnknownBytes);
        Assert.False(report.ObservesSubmission);
        Assert.Equal(0, callbacks);
        var input = await device.ReadInputReportAsync(length, TimeSpan.FromSeconds(1));
        Assert.Equal(id, input.ReportId);
        Assert.Equal(payload, input.Data);
    }

    [Fact]
    public void ShortOutputIsReportedOnceAndOpaqueFailurePreservesUncertainty()
    {
        var driver = new Loopback { ShortWrite = true };
        using var device = driver.Device;
        var partial = device.WriteReport(2, [1, 2, 3]);
        Assert.Equal(HidWriteOutcome.Failure, partial.Outcome);
        Assert.Equal((nuint)2, partial.ConfirmedBytes);
        Assert.Equal((nuint)1, partial.UnsubmittedBytes);
        Assert.Equal(1, driver.OutputCalls);
        driver.FailWrite = true;
        var failure = device.WriteReport(2, [3, 4]);
        Assert.Equal(HidWriteOutcome.Failure, failure.Outcome);
        Assert.Equal(-9, failure.Status);
        Assert.Equal((nuint)1, failure.ConfirmedBytes);
        Assert.Null(failure.SubmittedUnknownBytes);
        Assert.Equal((nuint)0, failure.UnsubmittedBytes);
        Assert.Equal(2, driver.OutputCalls);
    }

    private sealed class DelayedPayload : MemoryManager<byte>
    {
        private readonly byte[] bytes = [42];
        internal readonly ManualResetEventSlim Entered = new();
        internal readonly ManualResetEventSlim Resume = new();
        internal ReadOnlyMemory<byte> Payload => CreateMemory(bytes.Length);

        public override Span<byte> GetSpan()
        {
            Entered.Set();
            if (!Resume.Wait(TimeSpan.FromSeconds(5))) throw new TimeoutException();
            return bytes;
        }
        public override MemoryHandle Pin(int elementIndex = 0) => throw new NotSupportedException();
        public override void Unpin() { }
        protected override void Dispose(bool disposing)
        {
            if (disposing) { Resume.Dispose(); Entered.Dispose(); }
        }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task WorkerDelayedBeforeNativeExecutionHonorsCancelOrClose(bool close)
    {
        var driver = new Loopback();
        using var device = driver.Device;
        using var delay = new DelayedPayload();
        var pending = device.WriteReportAsync(4, delay.Payload);
        try
        {
            Assert.True(delay.Entered.Wait(TimeSpan.FromSeconds(3)));
            if (close) device.Close(); else device.CancelWrites();
        }
        finally { delay.Resume.Set(); }
        var result = await pending;
        Assert.Equal(close ? HidWriteOutcome.Failure : HidWriteOutcome.Cancelled, result.Outcome);
        Assert.Equal(close ? -5 : -11, result.Status);
        Assert.Equal((nuint)1, result.UnsubmittedBytes);
        Assert.Equal(0, driver.OutputCalls);
        if (!close) Assert.Equal(HidWriteOutcome.Success, device.WriteReport(2, [7]).Outcome);
    }

    [Fact]
    public async Task CancelIncludesQueuedLegacyAndReportedWritesAndRetainsActiveProgress()
    {
        using var entered = new ManualResetEventSlim();
        using var resume = new ManualResetEventSlim();
        var driver = new Loopback { Entered = entered, Resume = resume };
        using var device = driver.Device;
        var active = device.WriteReportAsync(0, new byte[] { 4, 5 }).AsTask();
        Task<HidWriteReport> queued;
        Task legacy;
        try
        {
            Assert.True(entered.Wait(TimeSpan.FromSeconds(3)));
            queued = device.WriteReportAsync(5, new byte[] { 42 }).AsTask();
            legacy = device.WriteOutputReportAsync(7, new byte[] { 99 }).AsTask();
            device.CancelWrites();
        }
        finally { resume.Set(); }
        var activeResult = await active.WaitAsync(TimeSpan.FromSeconds(3));
        Assert.Equal(HidWriteOutcome.Cancelled, activeResult.Outcome);
        Assert.Equal((nuint)2, activeResult.ConfirmedBytes);
        var queuedResult = await queued;
        Assert.Equal(HidWriteOutcome.Cancelled, queuedResult.Outcome);
        Assert.Equal((nuint)1, queuedResult.UnsubmittedBytes);
        await Assert.ThrowsAnyAsync<OperationCanceledException>(() => legacy);
        Assert.Equal(1, driver.OutputCalls);
        var input = await device.ReadInputReportAsync(2, TimeSpan.Zero);
        Assert.Equal(new byte[] { 4, 5 }, input.Data);
        await device.SendFeatureReportAsync(4, new byte[] { 6 });
        Assert.Equal(new byte[] { 6 }, await device.GetFeatureReportAsync(4, 1));
        Assert.Equal(HidWriteOutcome.Success, (await device.WriteReportAsync(1, new byte[] { 7 })).Outcome);
        device.Close();
        Assert.Equal(1, driver.Destroyed);
    }
}
