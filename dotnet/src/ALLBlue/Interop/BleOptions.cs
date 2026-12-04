using AllBlue.Endpoints;
using System.Runtime.InteropServices;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct SelectorInfo { internal BleUuidMatchKind Kind; internal nint Value; }
[StructLayout(LayoutKind.Sequential)]
internal struct CandidateInfo { internal SelectorInfo Service, Write, Notify, Flow; }

internal sealed unsafe partial class OpenChannel
{
    private SelectorInfo Selector(BleUuidMatch? selector)
    {
        if (selector == null) return default;
        ArgumentException.ThrowIfNullOrEmpty(selector.Value);
        return new() { Kind = selector.Kind, Value = Utf8(selector.Value) };
    }

    internal static uint DurationMs(TimeSpan duration)
    {
        ArgumentOutOfRangeException.ThrowIfLessThan(duration, TimeSpan.Zero);
        return Milliseconds(duration);
    }

    internal BleOptions BleOptions(BleEndpoint b, FlowOptions* flow)
    {
        if (b.PreferredMtu is < 23 or > 517) throw new ArgumentOutOfRangeException(nameof(b.PreferredMtu));
        var candidates = b.ProfileCandidates;
        int count = candidates.Count;
        CandidateInfo* native = null;
        if (count != 0)
        {
            native = (CandidateInfo*)Marshal.AllocCoTaskMem(checked(count * sizeof(CandidateInfo)));
            allocations.Add((nint)native);
            for (int i = 0; i < count; i++)
            {
                var c = candidates[i];
                native[i] = new() { Service = Selector(c.Service), Write = Selector(c.Write),
                    Notify = Selector(c.Notify), Flow = Selector(c.Flow) };
            }
        }
        return new() { Size = (uint)sizeof(BleOptions), DeviceId = Utf8(b.DeviceId),
            Profile = b.Profile, Service = Utf8(b.ServiceUuid), Write = Utf8(b.WriteUuid), Notify = Utf8(b.NotifyUuid),
            Flow = Utf8(b.FlowUuid), WithResponse = b.WriteWithResponse switch { true => 1, false => 0, null => -1 },
            Mode = b.WriteMode, Chunk = b.OverrideChunkSize, Custom = flow, Timeout = Milliseconds(b.ConnectTimeout),
            ServiceSelectionOrder = (nuint)b.ServiceSelectionOrder, Ring = b.RingCapacity,
            PreferredMtu = b.PreferredMtu ?? 0, StallTimeout = DurationMs(b.WriteStallTimeout),
            IvtFallback = (byte)(b.IvtFallbackOnCreditTimeout ? 1 : 0), Candidates = native, CandidateCount = (nuint)count,
            InterChunkDelay = DurationMs(b.InterChunkDelay) };
    }
}
