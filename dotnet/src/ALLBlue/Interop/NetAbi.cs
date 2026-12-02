using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace AllBlue.Interop;

internal struct BindingOptions
{
    internal nint Name;
    internal uint Index;
    internal nint LocalIp;
    internal ulong Handle;
    internal readonly NetworkBinding Copy() => new(Marshal.PtrToStringUTF8(Name), Index,
        Marshal.PtrToStringUTF8(LocalIp), Handle);
}
internal unsafe struct TcpOptions
{
    internal uint Size;
    internal nint Host;
    internal ushort Port;
    internal byte Nagle, DisableKeepalive;
    internal uint Timeout, Idle, Interval, Retries;
    internal nuint Receive, Send;
    internal BindingOptions* Bind;
}
internal unsafe struct UdpOptions
{
    internal uint Size;
    internal nint Host;
    internal ushort Port, LocalPort, MaxDatagram;
    internal byte Broadcast;
    internal nint Group;
    internal BindingOptions* Bind;
}
internal struct ProbeOptions
{
    internal UdpProbeTarget Target;
    internal nint Host;
    internal ushort Port, ResponsePort;
    internal uint Interval;
    internal nint Payload;
    internal nuint Length;
}
internal struct Candidate { internal nint Host; internal ushort Port; }
internal unsafe struct NetOptions
{
    internal uint Size;
    internal BindingOptions* Bind;
    internal ProbeOptions* Probes;
    internal nuint ProbeCount;
    internal nint* Services;
    internal nuint ServiceCount;
    internal Candidate* Candidates;
    internal nuint CandidateCount;
    internal nint Destination;
}
internal unsafe struct TxtRecord { internal nint Key; internal byte* Value; internal nuint Length; }
internal unsafe struct NetRecord
{
    internal nint Host;
    internal ushort Port;
    internal NetProtocol Protocol;
    internal BindingOptions Bind;
    internal nint Hostname, ServiceType;
    internal TxtRecord* Txt;
    internal nuint TxtCount;
    internal byte* Response;
    internal nuint Length;
}
internal struct AccessPoint { internal nint Ssid; internal WifiSecurity Security; }
internal struct HotspotInfo
{
    internal nint Ssid;
    internal byte Prefix;
    internal nint Gateway;
    internal BindingOptions Bind;
}
internal struct HotspotOptions
{
    internal uint Size;
    internal nint Ssid;
    internal byte Prefix, Persistent;
    internal WifiSecurity Security;
    internal nint Passphrase;
    internal uint Timeout;
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_open_tcp")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenTcp(TcpOptions* options, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_open_udp")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenUdp(UdpOptions* options, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_discover_net")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int DiscoverNet(NetOptions* options, delegate* unmanaged[Cdecl]<NetRecord*, nint, void> notify,
        nint context, out nint discoverer);

    [LibraryImport("allblue", EntryPoint = "allblue_wifi_scan")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WifiScan(uint timeout, delegate* unmanaged[Cdecl]<AccessPoint*, nint, void> notify, nint context);

    [LibraryImport("allblue", EntryPoint = "allblue_wifi_current")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WifiCurrent(delegate* unmanaged[Cdecl]<HotspotInfo*, nint, void> notify, nint context);

    [LibraryImport("allblue", EntryPoint = "allblue_wifi_connect")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WifiConnect(HotspotOptions* options, delegate* unmanaged[Cdecl]<HotspotInfo*, nint, void> notify,
        nint context, out nint session);

    [LibraryImport("allblue", EntryPoint = "allblue_wifi_session_close")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int WifiClose(nint session);
}
