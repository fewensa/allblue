using AllBlue.Exceptions;
using Xunit;

namespace AllBlue.Tests;

public class ProcessNetworkBindingTests
{
    [Fact]
    public void DesktopHostReportsUnsupported()
    {
        var binding = new NetworkBinding { NetworkHandle = 42 };
        var wifi = new WifiHotspotConfig("Station");
        Assert.Equal(ErrorCode.Unsupported, Assert.Throws<ALLBlueException>(
            () => ProcessNetworkBinding.Acquire(binding)).Code);
        Assert.Equal(ErrorCode.Unsupported, Assert.Throws<ALLBlueException>(
            () => ProcessNetworkBinding.Acquire(wifi, interactive: true)).Code);
    }
}
