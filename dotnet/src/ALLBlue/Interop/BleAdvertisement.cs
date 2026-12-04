using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Internal;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct BleMetadata
{
    internal nint LocalName;
    internal byte HasTxPower;
    internal short TxPower;
    internal nuint ServiceCount;
}

[StructLayout(LayoutKind.Sequential)]
internal struct AdvertisementInfo
{
    internal BleMetadata Metadata;
    internal nint Address;
    internal nuint ManufacturerCount;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct ManufacturerFrame
{
    internal ushort CompanyId;
    internal byte* Data;
    internal nuint Length;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct ServiceFrame
{
    internal byte* Uuid;
    internal nuint UuidLength;
    internal byte* Data;
    internal nuint Length;
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_device_ble_advertisement")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Advertisement(DeviceInfo* device, out AdvertisementInfo result);

    [LibraryImport("allblue", EntryPoint = "allblue_device_ble_manufacturer_record")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ManufacturerRecord(DeviceInfo* device, nuint index, out ManufacturerFrame result);

    [LibraryImport("allblue", EntryPoint = "allblue_device_ble_service_data")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ServiceData(DeviceInfo* device, nuint index, out ServiceFrame result);
}

internal unsafe struct Advertisement
{
    internal AdvertisementInfo Info;
    internal ManufacturerFrame* Manufacturers;
    internal ServiceFrame* Services;
    private DeviceInfo* source;

    private static volatile bool legacy;

    internal static Advertisement Borrow(DeviceInfo* device)
    {
        if (device->Transport != Transport.Ble || legacy) return default;
        var ad = new Advertisement { source = device };
        try { Errors.Check(Native.Advertisement(device, out ad.Info)); }
        catch (EntryPointNotFoundException)
        {
            // Packages pinned to an earlier native asset retain the ABI v1 view.
            legacy = true;
            return default;
        }
        return ad;
    }

    private readonly ManufacturerFrame Manufacturer(nuint i)
    {
        if (source == null) return Manufacturers[i];
        Errors.Check(Native.ManufacturerRecord(source, i, out var item));
        return item;
    }

    private readonly ServiceFrame Service(nuint i)
    {
        if (source == null) return Services[i];
        Errors.Check(Native.ServiceData(source, i, out var item));
        return item;
    }

    // Detach every borrowed field before the discovery callback returns.
    internal void Store(ref FieldWriter fields)
    {
        Info.Address = fields.Text(Info.Address);
        Info.Metadata.LocalName = fields.Text(Info.Metadata.LocalName);
        var manufacturers = fields.Reserve<ManufacturerFrame>(Info.ManufacturerCount);
        for (nuint i = 0; i < Info.ManufacturerCount; i++)
        {
            var frame = Manufacturer(i);
            frame.Data = fields.Bytes(frame.Data, frame.Length);
            if (manufacturers != null) manufacturers[i] = frame;
        }
        var services = fields.Reserve<ServiceFrame>(Info.Metadata.ServiceCount);
        for (nuint i = 0; i < Info.Metadata.ServiceCount; i++)
        {
            var frame = Service(i);
            frame.Uuid = fields.Bytes(frame.Uuid, frame.UuidLength);
            frame.Data = fields.Bytes(frame.Data, frame.Length);
            if (services != null) services[i] = frame;
        }
        Manufacturers = manufacturers;
        Services = services;
        source = null;
    }

    internal readonly DeviceDetail.BleDetail Copy(DeviceInfo device, string[] uuids)
    {
        var frames = new (ushort CompanyId, byte[] Data)[checked((int)Info.ManufacturerCount)];
        for (int i = 0; i < frames.Length; i++)
        {
            var frame = Manufacturer((nuint)i);
            frames[i] = (frame.CompanyId, new ReadOnlySpan<byte>(frame.Data, checked((int)frame.Length)).ToArray());
        }
        if (frames.Length == 0 && device.Manufacturer != null)
            frames = [(device.Company, new ReadOnlySpan<byte>(device.Manufacturer, checked((int)device.ManufacturerLength)).ToArray())];
        var services = new Dictionary<string, ReadOnlyMemory<byte>>();
        for (nuint i = 0; i < Info.Metadata.ServiceCount; i++)
        {
            var frame = Service(i);
            string uuid = Marshal.PtrToStringUTF8((nint)frame.Uuid, checked((int)frame.UuidLength))!;
            services[uuid] = new ReadOnlySpan<byte>(frame.Data, checked((int)frame.Length)).ToArray();
        }
        return new(device.Rssi, device.Connectable != 0, uuids, frames)
        {
            LocalName = Marshal.PtrToStringUTF8(Info.Metadata.LocalName),
            Address = Marshal.PtrToStringUTF8(Info.Address),
            TxPowerDbm = Info.Metadata.HasTxPower != 0 ? Info.Metadata.TxPower : null,
            ServiceData = services
        };
    }
}
