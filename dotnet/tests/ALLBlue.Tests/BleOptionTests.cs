using AllBlue.Endpoints;
using AllBlue.Interop;
using System.Runtime.InteropServices;
using Xunit;

namespace AllBlue.Tests;

public class BleOptionTests
{
    [Fact]
    public unsafe void BleOptionsPreserveNativeDefaultsAndExactCallerValues()
    {
        using var open = new OpenChannel();
        var ep = new BleEndpoint("selected");
        var defaults = open.BleOptions(ep, null);
        Assert.Equal(0, defaults.PreferredMtu);
        Assert.Equal(0u, defaults.StallTimeout);
        Assert.Equal(0, defaults.IvtFallback);
        Assert.Equal(0u, defaults.InterChunkDelay);
        Assert.True(defaults.Candidates == null);
        var opts = open.BleOptions(ep with {
            PreferredMtu = 247, WriteStallTimeout = TimeSpan.FromSeconds(3), IvtFallbackOnCreditTimeout = true,
            InterChunkDelay = TimeSpan.FromMilliseconds(8), ProfileCandidates = [
                new(BleUuidMatch.Exact("ff00"), BleUuidMatch.Exact("ff02")),
                new(BleUuidMatch.Prefix("0000fff0-"), BleUuidMatch.Pattern("0000fff1-*"), BleUuidMatch.Exact("fff2"))]
        }, null);
        Assert.Equal(247, opts.PreferredMtu);
        Assert.Equal(3000u, opts.StallTimeout);
        Assert.Equal(1, opts.IvtFallback);
        Assert.Equal(8u, opts.InterChunkDelay);
        Assert.Equal((nuint)2, opts.CandidateCount);
        Assert.Equal("ff00", Marshal.PtrToStringUTF8(opts.Candidates[0].Service.Value));
        Assert.Equal(BleUuidMatchKind.Pattern, opts.Candidates[1].Write.Kind);
        Assert.Equal("0000fff1-*", Marshal.PtrToStringUTF8(opts.Candidates[1].Write.Value));
        Assert.Equal(0, opts.Candidates[1].Flow.Value);
        Assert.Throws<ArgumentOutOfRangeException>(() => open.BleOptions(ep with { PreferredMtu = 22 }, null));
        Assert.Throws<ArgumentOutOfRangeException>(() => open.BleOptions(ep with { WriteStallTimeout = TimeSpan.FromTicks(-1) }, null));
        using var loop = new Loopback();
        Assert.Null(loop.Channel.Ble);
    }
}
