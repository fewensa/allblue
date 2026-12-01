using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Internal;

namespace AllBlue.Interop;

internal sealed class SafeDiscovererHandle(DiscoveryEvents events) : SubscriptionHandle(events)
{
    protected override void Drain(nint value) => Native.DiscoverStop(value);
}

internal sealed unsafe class DiscoveryEvents : EventQueue<DeviceInfo, ALLBlueDevice>
{
    protected override void Store(ref DeviceInfo item, ref FieldWriter fields)
    {
        item.Id = fields.Text(item.Id);
        item.Name = fields.Text(item.Name);
        item.Serial = fields.Text(item.Serial);
        item.Path = fields.Text(item.Path);
        item.Manufacturer = fields.Bytes(item.Manufacturer, item.ManufacturerLength);
        item.Services = fields.TextArray(item.Services, item.ServiceCount);
    }
    protected override ALLBlueDevice Copy(DeviceInfo info) => info.Copy();

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Received(DeviceInfo* info, nint context) =>
        ((DiscoveryEvents)GCHandle.FromIntPtr(context).Target!).Publish(*info);
}

internal static unsafe class Discovery
{
    internal static IReadOnlyList<ALLBlueDevice> Snapshot(Transport transport, Func<ALLBlueDevice, bool>? filter)
    {
        Errors.Check(Native.Devices(transport, 0, 0, out var list, out var count));
        try
        {
            var result = new List<ALLBlueDevice>(checked((int)count));
            for (int i = 0; i < (int)count; i++)
            {
                var item = list[i].Copy();
                if (filter?.Invoke(item) != false) result.Add(item);
            }
            return result;
        }
        finally { Native.DevicesFree(list, count); }
    }

    internal static SafeDiscovererHandle Start(Transport transport, DiscoveryEvents events)
    {
        var handle = new SafeDiscovererHandle(events);
        try
        {
            Errors.Check(Native.Discover(transport, 0, &DiscoveryEvents.Received, handle.Context, out var discoverer));
            handle.Attach(discoverer);
            return handle;
        }
        catch { handle.Failed(); throw; }
    }
}
