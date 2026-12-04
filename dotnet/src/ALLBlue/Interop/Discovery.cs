using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Internal;

namespace AllBlue.Interop;

internal sealed class SafeDiscovererHandle(Doorbell events) : SubscriptionHandle(events)
{
    protected override void Drain(nint value) => Native.DiscoverStop(value);
}

internal struct DiscoveryRecord
{
    internal DeviceInfo Device;
    internal Advertisement Advertisement;
}

internal sealed unsafe class DiscoveryEvents : EventQueue<DiscoveryRecord, ALLBlueDevice>
{
    internal volatile bool Ended;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Complete(nint context)
    {
        var events = (DiscoveryEvents)GCHandle.FromIntPtr(context).Target!;
        events.Ended = true;
        events.Ring();
    }

    protected override void Store(ref DiscoveryRecord record, ref FieldWriter fields)
    {
        record.Advertisement.Store(ref fields);
        ref var item = ref record.Device;
        item.Id = fields.Text(item.Id);
        item.Name = fields.Text(item.Name);
        item.Serial = fields.Text(item.Serial);
        item.Path = fields.Text(item.Path);
        item.Manufacturer = fields.Bytes(item.Manufacturer, item.ManufacturerLength);
        item.Services = fields.TextArray(item.Services, item.ServiceCount);
    }
    protected override ALLBlueDevice Copy(DiscoveryRecord record) => record.Device.Copy(record.Advertisement);

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Received(DeviceInfo* info, nint context) =>
        ((DiscoveryEvents)GCHandle.FromIntPtr(context).Target!).Publish(new DiscoveryRecord { Device = *info, Advertisement = Advertisement.Borrow(info) });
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
                var item = list[i].Copy(Advertisement.Borrow(list + i));
                if (filter?.Invoke(item) != false) result.Add(item);
            }
            return result;
        }
        finally { Native.DevicesFree(list, count); }
    }

    internal static SafeDiscovererHandle Start(Transport transport, DiscoveryEvents events, ClassicDiscoveryOptions? options = null, bool interactive = false)
    {
        var handle = new SafeDiscovererHandle(events);
        try
        {
            nint discoverer;
            Errors.Check(options is null ? Native.DiscoverWithOptions(transport, (byte)(interactive ? 1 : 0), 0,
                    &DiscoveryEvents.Received, handle.Context, out discoverer)
                : Native.DiscoverClassic((byte)(options.IncludeCached ? 1 : 0), &DiscoveryEvents.Complete, 0,
                    &DiscoveryEvents.Received, handle.Context, out discoverer));
            handle.Attach(discoverer);
            return handle;
        }
        catch { handle.Failed(); throw; }
    }
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_discover_with_options")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int DiscoverWithOptions(Transport transport, byte interactive, nint filter,
        delegate* unmanaged[Cdecl]<DeviceInfo*, nint, void> onDevice, nint context, out nint discoverer);
}
