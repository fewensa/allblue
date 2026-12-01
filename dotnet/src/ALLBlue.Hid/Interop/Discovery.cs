using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Internal;

namespace AllBlue.Hid.Interop;

internal sealed class SafeDiscovererHandle(DiscoveryEvents events) : SubscriptionHandle(events)
{
    protected override void Drain(nint value) => Native.DiscoverStop(value);
}

internal sealed unsafe class DiscoveryEvents : EventQueue<HidInfo, ALLBlueHidInfo>
{
    protected override void Store(ref HidInfo item, ref FieldWriter fields)
    {
        item.Id = fields.Text(item.Id);
        item.Serial = fields.Text(item.Serial);
        item.Path = fields.Text(item.Path);
        item.Manufacturer = fields.Text(item.Manufacturer);
        item.Product = fields.Text(item.Product);
    }
    protected override ALLBlueHidInfo Copy(HidInfo info) => info.Copy();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Received(HidInfo* info, nint context) =>
        ((DiscoveryEvents)GCHandle.FromIntPtr(context).Target!).Publish(*info);
}

internal static unsafe class Discovery
{
    internal static IReadOnlyList<ALLBlueHidInfo> Snapshot(Func<ALLBlueHidInfo, bool>? filter)
    {
        Errors.Check(Native.Devices(0, 0, out var list, out var count));
        try
        {
            var result = new List<ALLBlueHidInfo>(checked((int)count));
            for (int i = 0; i < (int)count; i++)
            {
                var item = list[i].Copy();
                if (filter?.Invoke(item) != false) result.Add(item);
            }
            return result;
        }
        finally { Native.DevicesFree(list, count); }
    }

    internal static SafeDiscovererHandle Start(DiscoveryEvents events)
    {
        var handle = new SafeDiscovererHandle(events);
        try
        {
            Errors.Check(Native.Discover(0, &DiscoveryEvents.Received, handle.Context, out var discoverer));
            handle.Attach(discoverer);
            return handle;
        }
        catch { handle.Failed(); throw; }
    }
}
