using AllBlue.Interop;

namespace AllBlue;

public enum BleAdapterState { Unknown, On, Off, Unauthorized, Unsupported }
public sealed record BleMtu(uint? AttMtu, uint? MaxWritePayload, uint? PeerLimit, uint? EffectivePayload);
public sealed record BleProfileInfo(string ServiceUuid, string WriteUuid, string? NotifyUuid, string? FlowUuid,
    bool WriteWithResponse, WriteMode WriteMode);

public static class ALLBlueBle
{
    public static ValueTask<BleAdapterState> AdapterStateAsync(CancellationToken ct = default)
        => new(Task.Run(() => { Errors.Check(Native.AdapterState(out var state)); return state; }, ct));

    public static IAsyncEnumerable<BleAdapterState> WatchAdapterStateAsync(CancellationToken ct = default)
        => new CancellableWatch<BleAdapterState>(token => BleObservers.AdapterStates(token), ct);
}

public sealed class BleChannel
{
    private readonly SafeChannelHandle handle;
    internal BleChannel(SafeChannelHandle handle) => this.handle = handle;

    public ValueTask<byte[]> ReadCharacteristicAsync(string characteristicUuid, string? serviceUuid = null,
        TimeSpan? timeout = null, CancellationToken ct = default)
        => new(Task.Run(() => Read(characteristicUuid, serviceUuid, timeout ?? TimeSpan.FromSeconds(2)), ct));

    private unsafe byte[] Read(string characteristic, string? service, TimeSpan timeout)
    {
        ArgumentException.ThrowIfNullOrEmpty(characteristic);
        using var scope = new OpenChannel();
        uint ms = timeout == Timeout.InfiniteTimeSpan ? uint.MaxValue : OpenChannel.DurationMs(timeout);
        Span<byte> value = stackalloc byte[512]; // Maximum ATT attribute value, one GATT read.
        fixed (byte* buffer = value)
        {
            Errors.Check(Native.ReadCharacteristic(handle, scope.Text(service), scope.Text(characteristic),
                buffer, (nuint)value.Length, ms, out var length));
            return value[..checked((int)length)].ToArray();
        }
    }

    public ValueTask<BleMtu> GetMtuAsync(CancellationToken ct = default)
        => new(Task.Run(() => { Errors.Check(Native.Mtu(handle, out var mtu)); return mtu.Copy(); }, ct));

    public ValueTask<BleProfileInfo> GetProfileInfoAsync(CancellationToken ct = default)
        => new(Task.Run(() => { Errors.Check(Native.Profile(handle, out var profile)); return profile.Copy(); }, ct));

    public IAsyncEnumerable<BleMtu> WatchMtuAsync(CancellationToken ct = default)
        => new CancellableWatch<BleMtu>(token => BleObservers.MtuChanges(handle, token), ct);
}
