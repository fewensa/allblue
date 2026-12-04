using AllBlue.Exceptions;
using System.Buffers;
using Xunit;

namespace AllBlue.Tests;

public class PreparedWriteTests
{
    // Task.Run fetches the span after scheduling. Hold the worker at this exact
    // boundary so cancellation cannot depend on thread-pool timing.
    private sealed class DelayedBuffer : MemoryManager<byte>
    {
        private readonly byte[] bytes = [1, 2, 3];
        internal readonly ManualResetEventSlim Entered = new();
        internal readonly ManualResetEventSlim Resume = new();
        internal ReadOnlyMemory<byte> Buffer => CreateMemory(bytes.Length);
        public override Span<byte> GetSpan()
        {
            Entered.Set();
            if (!Resume.Wait(TimeSpan.FromSeconds(5))) throw new TimeoutException();
            return bytes;
        }
        public override MemoryHandle Pin(int index = 0) => throw new NotSupportedException();
        public override void Unpin() { }
        protected override void Dispose(bool disposing) { if (disposing) { Entered.Dispose(); Resume.Dispose(); } }
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task WritesEnterCutoffBeforeWorkerRuns(bool reported)
    {
        using var driver = new Loopback();
        var channel = driver.Channel;
        using var delay = new DelayedBuffer();
        int submitted = 0;
        var report = reported ? channel.WriteReportAsync(delay.Buffer, () => submitted++).AsTask() : null;
        var stream = reported ? null : channel.WriteAsync(delay.Buffer).AsTask();
        try
        {
            Assert.True(delay.Entered.Wait(TimeSpan.FromSeconds(2)));
            channel.CancelWrites();
        }
        finally { delay.Resume.Set(); }
        if (report != null)
        {
            var result = await report;
            Assert.Equal(WriteOutcome.Cancelled, result.Outcome);
            Assert.Equal((nuint)0, result.ConfirmedBytes);
            Assert.Equal((nuint)3, result.UnsubmittedBytes);
            Assert.Equal((nuint)0, result.SubmittedUnknownBytes);
            Assert.Equal(0, submitted);
        }
        else await Assert.ThrowsAsync<ALLBlueOperationCanceledException>(() => stream!);
        Assert.Empty(channel.TryRead());
        var next = await channel.WriteReportAsync(new byte[] { 9 });
        Assert.Equal(WriteOutcome.Success, next.Outcome);
        Assert.Equal(new byte[] { 9 }, channel.ReadExact(1, TimeSpan.FromSeconds(1)));
    }
}
