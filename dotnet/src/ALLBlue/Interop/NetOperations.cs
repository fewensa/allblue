using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Endpoints;
using AllBlue.Internal;
using AllBlue.Exceptions;

namespace AllBlue.Interop;

internal sealed unsafe partial class OpenChannel
{
    internal static uint TimeoutMs(TimeSpan timeout) => Milliseconds(timeout);
    internal nint Text(string? value) => Utf8(value);
    internal BindingOptions Binding(NetworkBinding? b) => new() { Name = Utf8(b?.InterfaceName),
        Index = b?.InterfaceIndex ?? 0, LocalIp = Utf8(b?.LocalIp), Handle = b?.NetworkHandle ?? 0 };

    internal HotspotOptions Hotspot(WifiHotspotConfig config) => new() {
        Size = (uint)sizeof(HotspotOptions), Ssid = Text(config.Ssid),
        Prefix = (byte)(config.Match == SsidMatch.Prefix ? 1 : 0), Persistent = (byte)(config.JoinOnce ? 0 : 1),
        Security = config.Security, Passphrase = Text(config.Passphrase), Timeout = TimeoutMs(config.Timeout)
    };

    private T WithTcp<T>(TcpEndpoint endpoint, EndpointCall<T> apply)
    {
        var bind = Binding(endpoint.Bind);
        var wifi = endpoint.Wifi is null ? default : Hotspot(endpoint.Wifi);
        var keep = endpoint.Keepalive;
        var options = new TcpOptions { Size = (uint)sizeof(TcpOptions), Host = Utf8(endpoint.Host),
            Port = endpoint.Port, Nagle = (byte)(endpoint.NoDelay ? 0 : 1), DisableKeepalive = (byte)(keep == null ? 1 : 0),
            Timeout = Milliseconds(endpoint.ConnectTimeout), Idle = keep?.IdleSeconds ?? 0, Interval = keep?.IntervalSeconds ?? 0,
            ReadCapacity = endpoint.ReadBufferCapacity, OverflowPolicy = (nuint)endpoint.OverflowPolicy,
            Retries = keep?.Retries ?? 0, Receive = endpoint.ReceiveBufferSize, Send = endpoint.SendBufferSize,
            Bind = endpoint.Bind == null ? null : &bind, Wifi = endpoint.Wifi is null ? null : &wifi };
        return apply(5, &options);
    }

    private T WithUdp<T>(UdpEndpoint endpoint, EndpointCall<T> apply)
    {
        var bind = Binding(endpoint.Bind);
        var wifi = endpoint.Wifi is null ? default : Hotspot(endpoint.Wifi);
        var options = new UdpOptions { Size = (uint)sizeof(UdpOptions), Host = Utf8(endpoint.RemoteHost),
            Port = endpoint.RemotePort, LocalPort = endpoint.LocalPort, MaxDatagram = endpoint.MaxDatagramSize,
            Broadcast = (byte)(endpoint.Broadcast ? 1 : 0), Group = Utf8(endpoint.MulticastGroup),
            Bind = endpoint.Bind == null ? null : &bind, Wifi = endpoint.Wifi is null ? null : &wifi };
        return apply(6, &options);
    }

    internal SafeDiscovererHandle DiscoverNet(NetDiscoveryOptions request, NetEvents events)
    {
        if ((request.StopUdpOnFirstMatch || request.UdpProbes.Any(p =>
                p.StartAfter != TimeSpan.Zero ||
                p.Target is UdpProbeTarget.DirectedBroadcast or UdpProbeTarget.HostSweep)) &&
            !SupportsNetScheduling.Value)
            throw new ALLBlueException(ErrorCode.Unsupported, "UDP probe scheduling is unavailable");
        var bind = Binding(request.Bind);
        var probes = request.UdpProbes.Select(p =>
        {
            nint payload = Marshal.AllocCoTaskMem(p.Payload.Length);
            allocations.Add(payload);
            p.Payload.Span.CopyTo(new Span<byte>((void*)payload, p.Payload.Length));
            return new ProbeOptions { Target = p.Target, Host = Utf8(p.Host), Port = p.Port,
                ResponsePort = p.ResponsePort, Interval = Milliseconds(p.Interval), Payload = payload,
                Length = (nuint)p.Payload.Length };
        }).ToArray();
        var schedules = request.UdpProbes.Select(p => new ProbeSchedule {
            StartAfter = Milliseconds(p.StartAfter), MaxHosts = p.MaxHosts
        }).ToArray();
        var candidates = request.TcpCandidates.Select(c => new Candidate { Host = Utf8(c.Host), Port = c.Port }).ToArray();
        var services = request.MdnsServiceTypes.Select(Utf8).ToArray();
        fixed (ProbeOptions* pp = probes)
        fixed (ProbeSchedule* schedule = schedules)
        fixed (Candidate* cp = candidates)
        fixed (nint* sp = services)
        {
            var options = new NetOptions { Size = (uint)sizeof(NetOptions), Bind = request.Bind == null ? null : &bind,
                Probes = pp, ProbeCount = (nuint)probes.Length, Candidates = cp, CandidateCount = (nuint)candidates.Length,
                Services = sp, ServiceCount = (nuint)services.Length, Destination = Utf8(request.MdnsDestination),
                RepeatResponses = (byte)(request.DeduplicateResponses ? 0 : 1),
                Schedules = schedule, OnFinished = &NetEvents.Finished,
                StopUdpOnFirstMatch = (byte)(request.StopUdpOnFirstMatch ? 1 : 0),
                DeferUdpMatch = (byte)(request.StopUdpOnFirstMatch && request.Filter is not null ? 1 : 0) };
            var handle = new SafeDiscovererHandle(events);
            try
            {
                nint scan;
                try
                {
                    Errors.Check(Native.DiscoverNetWithAccess(&options, (byte)(request.Interactive ? 1 : 0), 0,
                        &NetEvents.Receive, handle.Context, out scan));
                }
                catch (EntryPointNotFoundException e)
                {
                    if (request.Interactive) throw new ALLBlueException(ErrorCode.Unsupported, e.Message);
                    Errors.Check(Native.DiscoverNet(&options, &NetEvents.Receive, handle.Context, out scan));
                }
                handle.Attach(scan);
                return handle;
            }
            catch { handle.Failed(); throw; }
        }
    }

    private static readonly Lazy<bool> SupportsNetScheduling = new(() =>
        global::ALLBlue.Resolver.NativeResolver.HasSymbol("allblue", "allblue_net_accept_udp"));
}

internal struct DiscoveredNetRecord
{
    internal NetRecord Record;
    internal nint Instance;
}

internal sealed unsafe class NetEvents : EventQueue<DiscoveredNetRecord, ALLBlueDevice>
{
    internal volatile bool Ended;
    internal int Status;
    internal string? Diagnostic;

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Finished(int status, nint diagnostic, nint context)
    {
        var events = (NetEvents)GCHandle.FromIntPtr(context).Target!;
        events.Status = status;
        events.Diagnostic = Marshal.PtrToStringUTF8(diagnostic);
        events.Ended = true;
        events.Ring();
    }

    protected override void Store(ref DiscoveredNetRecord value, ref FieldWriter fields)
    {
        value.Instance = fields.Text(value.Instance);
        ref var item = ref value.Record;
        item.Host = fields.Text(item.Host);
        item.Hostname = fields.Text(item.Hostname);
        item.ServiceType = fields.Text(item.ServiceType);
        item.Bind.Name = fields.Text(item.Bind.Name);
        item.Bind.LocalIp = fields.Text(item.Bind.LocalIp);
        item.Response = fields.Bytes(item.Response, item.Length);
        var borrowed = item.Txt;
        item.Txt = fields.Array(borrowed, item.TxtCount);
        for (nuint i = 0; i < item.TxtCount; i++)
        {
            var record = borrowed[i];
            record.Key = fields.Text(record.Key);
            record.Value = fields.Bytes(record.Value, record.Length);
            if (item.Txt != null) item.Txt[i] = record;
        }
    }

    protected override ALLBlueDevice Copy(DiscoveredNetRecord recordValue)
    {
        var info = recordValue.Record;
        var txt = new (string, byte[])[checked((int)info.TxtCount)];
        for (int i = 0; i < txt.Length; i++)
        {
            var record = info.Txt[i];
            txt[i] = (Marshal.PtrToStringUTF8(record.Key)!,
                new ReadOnlySpan<byte>(record.Value, checked((int)record.Length)).ToArray());
        }
        var detail = new NetDetail(Marshal.PtrToStringUTF8(info.Host)!, info.Port, info.Protocol,
            info.Bind.Copy(), Marshal.PtrToStringUTF8(info.Hostname), Marshal.PtrToStringUTF8(info.ServiceType),
            txt, new ReadOnlySpan<byte>(info.Response, checked((int)info.Length)).ToArray())
            { ServiceInstanceName = Marshal.PtrToStringUTF8(recordValue.Instance) };
        var scheme = detail.Protocol == NetProtocol.Tcp ? "tcp" : "udp";
        return new($"{scheme}://{detail.Host}:{detail.Port}", string.IsNullOrEmpty(detail.ServiceInstanceName) ? detail.Hostname : detail.ServiceInstanceName, Transport.Net, detail);
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    internal static void Receive(NetRecord* info, nint context) =>
        ((NetEvents)GCHandle.FromIntPtr(context).Target!).Publish(new DiscoveredNetRecord { Record = *info, Instance = Native.InstanceName(info) });
}
