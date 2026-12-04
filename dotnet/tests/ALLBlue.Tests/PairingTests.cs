using AllBlue.Endpoints;
using Xunit;

namespace AllBlue.Tests;

public class PairingTests
{
    private const string Confirm = "00:11:22:33:44:55";
    private static bool Fixture => Environment.GetEnvironmentVariable("ALLBLUE_PAIRING_FIXTURE") == "1";

    [Theory]
    [InlineData(Confirm, PairingKind.Confirm, AccessStatus.Ready)]
    [InlineData("00:11:22:33:44:66", PairingKind.RequestPin, AccessStatus.Ready)]
    [InlineData("00:11:22:33:44:67", PairingKind.DisplayPin, AccessStatus.Ready)]
    [InlineData("00:11:22:33:44:68", null, AccessStatus.Ready)]
    [InlineData("00:11:22:33:44:69", null, AccessStatus.Unsupported)]
    [InlineData(Confirm, PairingKind.Confirm, AccessStatus.Denied)]
    [InlineData(Confirm, PairingKind.Confirm, AccessStatus.Cancelled)]
    public async Task HostedPairing(string id, PairingKind? kind, AccessStatus expected)
    {
        if (!Fixture) return;
        var request = AccessRequest.Pair(new ClassicEndpoint(id), (prompt, _) =>
        {
            Assert.Equal(id, prompt.DeviceId);
            Assert.Equal(kind, prompt.Kind);
            Assert.Equal(kind == PairingKind.Confirm ? 321456u : (uint?)null, prompt.Passkey);
            if (kind == PairingKind.DisplayPin) Assert.Equal("0042", prompt.DisplayPin);
            return ValueTask.FromResult(expected switch {
                AccessStatus.Denied => PairingReply.Reject,
                AccessStatus.Cancelled => PairingReply.Cancel,
                _ when kind == PairingKind.RequestPin => PairingReply.Pin("1234"),
                _ => PairingReply.Accept
            });
        });
        using var passive = await ALLBlue.AccessStatusAsync(request);
        Assert.Equal(AccessStatus.PairingNeeded, passive.Status);
        using var outcome = await ALLBlue.RequestAccessAsync(request, timeout: TimeSpan.FromSeconds(2));
        Assert.Equal(expected, outcome.Status);
        if (expected == AccessStatus.Ready)
        {
            var endpoint = Assert.IsType<ClassicEndpoint>(outcome.Endpoint);
            Assert.Equal(id, endpoint.DeviceId);
            if (id == Confirm && Environment.GetEnvironmentVariable("ALLBLUE_PAIRING_PEER_CASES") == "1")
            {
                using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(2));
                await using var channel = await ALLBlue.OpenAsync(endpoint, new OpenOptions(Interactive: false), limit.Token);
                await channel.WriteAsync(new byte[] { 0x43 }, limit.Token);
                var echo = new byte[1];
                await channel.ReadExactlyAsync(echo, limit.Token);
                Assert.Equal((byte)0x43, echo[0]);
            }
        }
        else Assert.Null(outcome.Endpoint);
    }

    [Theory]
    [InlineData(false, AccessStatus.Timeout)]
    [InlineData(true, AccessStatus.Cancelled)]
    public async Task LateReply(bool userCancel, AccessStatus expected)
    {
        if (!Fixture) return;
        using var stop = new CancellationTokenSource();
        var seen = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var reply = new TaskCompletionSource<PairingReply>(TaskCreationOptions.RunContinuationsAsynchronously);
        var request = AccessRequest.Pair(new ClassicEndpoint(Confirm), (_, _) =>
        {
            seen.SetResult();
            return new ValueTask<PairingReply>(reply.Task);
        });
        var pairing = ALLBlue.RequestAccessAsync(request,
            timeout: TimeSpan.FromMilliseconds(userCancel ? 2000 : 250), ct: stop.Token);
        try
        {
            await seen.Task.WaitAsync(TimeSpan.FromSeconds(2));
            if (userCancel) stop.Cancel();
            using var outcome = await pairing.AsTask().WaitAsync(TimeSpan.FromSeconds(3));
            Assert.Equal(expected, outcome.Status);
            Assert.Null(outcome.Endpoint);
        }
        finally { reply.TrySetResult(PairingReply.Accept); }
    }
}
