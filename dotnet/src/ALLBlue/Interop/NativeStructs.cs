using System.Runtime.InteropServices;
using AllBlue.Endpoints;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct FlowOptions
{
    internal uint Size, Credits, Mtu;
    internal delegate* unmanaged[Cdecl]<byte*, nuint, int*, int*, nint, void> Parse;
    internal nint Context;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct BleOptions
{
    internal uint Size;
    internal nint DeviceId;
    internal BleProfile Profile;
    internal nint Service, Write, Notify, Flow;
    internal int WithResponse;
    internal WriteMode Mode;
    internal nuint Chunk;
    internal FlowOptions* Custom;
    internal uint Timeout;
    internal nuint Ring;
    internal ushort PreferredMtu;
    internal byte IvtFallback;
    internal uint StallTimeout;
    internal nuint ServiceSelectionOrder;
}

[StructLayout(LayoutKind.Sequential)]
internal struct ClassicOptions
{
    internal uint Size;
    internal nint DeviceId, Spp, Protocol;
    internal byte Secure;
    internal uint Timeout;
    internal nuint Ring;
    internal byte RfcommChannel;
    internal nuint OverflowPolicy;
}

[StructLayout(LayoutKind.Sequential)]
internal struct UsbOptions
{
    internal uint Size;
    internal ushort Vid, Pid;
    internal nint Serial;
    internal int Interface, In, Out;
    internal UsbBackend Backend;
    internal int Fd;
    internal uint Timeout;
    internal nuint Ring;
    internal nint DeviceId;
    internal byte HasConfigurationValue, ConfigurationValue, HasAlternateSetting, AlternateSetting;
    internal sbyte DetachKernelDriver;
    internal nuint ZeroLengthInPolicy;
}

[StructLayout(LayoutKind.Sequential)]
internal struct SerialOptions
{
    internal uint Size;
    internal nint Path;
    internal uint Baud;
    internal byte Bits;
    internal SerialParity Parity;
    internal SerialStopBits Stop;
    internal SerialFlowControl Flow;
    internal int Fd;
    internal ushort Vid, Pid;
    internal nuint Ring;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct DriverTable
{
    internal uint Size;
    internal nint Context;
    internal delegate* unmanaged[Cdecl]<nint, nint, void> Bind;
    internal delegate* unmanaged[Cdecl]<nint, nuint> MaxPacket;
    internal delegate* unmanaged[Cdecl]<nint, byte> Ready;
    internal delegate* unmanaged[Cdecl]<nint, byte*, nuint, nuint*, int> Write;
    internal delegate* unmanaged[Cdecl]<nint, int> Close;
    internal delegate* unmanaged[Cdecl]<nint, void> Destroy;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct DeviceInfo
{
    internal uint Size;
    internal nint Id, Name;
    internal Transport Transport;
    internal short Rssi;
    internal byte Connectable, Paired;
    internal ushort Vid, Pid;
    internal int Interface;
    internal nint Serial, Path;
    internal byte* Manufacturer;
    internal nuint ManufacturerLength;
    internal ushort Company;
    internal nint* Services;
    internal nuint ServiceCount;

    internal readonly ALLBlueDevice Copy()
    {
        string[] services = new string[checked((int)ServiceCount)];
        for (int i = 0; i < services.Length; i++) services[i] = Marshal.PtrToStringUTF8(Services[i])!;
        string? serial = Marshal.PtrToStringUTF8(Serial);
        DeviceDetail detail = Transport switch
        {
            Transport.Ble => new DeviceDetail.BleDetail(Rssi, Connectable != 0, services, Manufacturer == null ? [] :
                [(Company, new ReadOnlySpan<byte>(Manufacturer, checked((int)ManufacturerLength)).ToArray())]),
            Transport.Classic => new DeviceDetail.ClassicDetail(Paired != 0, Rssi == 0 ? null : Rssi,
                services.Where(s => Guid.TryParse(s, out _)).ToArray(),
                services.Where(s => !Guid.TryParse(s, out _)).ToArray()),
            Transport.Usb => new DeviceDetail.UsbDetail(Vid, Pid, serial, Interface),
            Transport.Serial => new DeviceDetail.SerialDetail(Marshal.PtrToStringUTF8(Path)!, Vid == 0 ? null : Vid,
                Pid == 0 ? null : Pid, serial),
            _ => throw new InvalidDataException("Unknown native transport.")
        };
        return new ALLBlueDevice(Marshal.PtrToStringUTF8(Id)!, Marshal.PtrToStringUTF8(Name), Transport, detail);
    }
}
