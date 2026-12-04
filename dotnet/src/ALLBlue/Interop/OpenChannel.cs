using System.Runtime.InteropServices;
using AllBlue.Endpoints;

namespace AllBlue.Interop;

internal sealed unsafe partial class OpenChannel : IDisposable
{
    private readonly List<nint> allocations = new(6);

    private nint Utf8(string? value)
    {
        if (value == null) return 0;
        if (value.Contains('\0')) throw new ArgumentException("Embedded NUL in endpoint string.");
        var p = Marshal.StringToCoTaskMemUTF8(value);
        allocations.Add(p);
        return p;
    }
    public void Dispose()
    {
        foreach (nint p in allocations) Marshal.FreeCoTaskMem(p);
    }

    private static uint Milliseconds(TimeSpan timeout) => checked((uint)Math.Ceiling(timeout.TotalMilliseconds));

    internal ALLBlueChannel Open(Endpoint endpoint, OpenControl control, bool interactive, CancellationToken ct)
    {
        nint channel;
        GCHandle context = default;
        if (endpoint is CustomEndpoint custom)
        {
            control.CheckRemaining(ct);
            channel = ExternalDriver.Open(custom);
            try { control.CheckRemaining(ct); }
            catch { Native.Free(channel); throw; }
        }
        else
        {
            channel = WithEndpoint(endpoint, (kind, typed) => control.Open(kind, typed, interactive, ct), out context);
        }
        var handle = new SafeChannelHandle(channel, context);
        bool hasBle = endpoint is BleEndpoint or CustomEndpoint { Driver: ICustomGattDriver };
        return new ALLBlueChannel(handle, hasBle) { NetInfo = endpoint is TcpEndpoint ? NetInfoReader.Snapshot(handle) : null };
    }

    internal delegate T EndpointCall<T>(int kind, void* options);

    internal T WithEndpoint<T>(Endpoint endpoint, EndpointCall<T> apply, out GCHandle context)
    {
        ArgumentNullException.ThrowIfNull(endpoint);
        context = default;
        try
        {
            switch (endpoint)
            {
                case TcpEndpoint tcp: return WithTcp(tcp, apply);
                case UdpEndpoint udp: return WithUdp(udp, apply);
                case BleEndpoint b:
                    FlowOptions flow = default;
                    if (b.CustomFlow != null) flow = FlowParser.Create(b.CustomFlow, out context);
                    var ble = BleOptions(b, context.IsAllocated ? &flow : null);
                    return apply(1, &ble);
                case ClassicEndpoint c:
                    if (c.RfcommChannel is 0 or > 30)
                        throw new ArgumentOutOfRangeException(nameof(c.RfcommChannel));
                    var classic = new ClassicOptions { Size = (uint)sizeof(ClassicOptions), DeviceId = Utf8(c.DeviceId),
                        RfcommChannel = c.RfcommChannel ?? 0, Spp = Utf8(c.SppUuid), Protocol = Utf8(c.MfiProtocol), Secure = (byte)(c.Secure ? 1 : 0),
                        Timeout = Milliseconds(c.ConnectTimeout), OverflowPolicy = (nuint)c.OverflowPolicy, Ring = c.RingCapacity };
                    return apply(2, &classic);
                case UsbEndpoint u:
                    var usb = new UsbOptions { Size = (uint)sizeof(UsbOptions), Vid = u.Vid, Pid = u.Pid,
                        Serial = Utf8(u.SerialNumber), Interface = u.InterfaceNumber, In = u.InEndpoint,
                        Out = u.OutEndpoint, Backend = u.Backend, Fd = u.AndroidFd, ZeroLengthInPolicy = (nuint)u.ZeroLengthInPolicy,
                        Timeout = Milliseconds(u.OpenTimeout), Ring = u.RingCapacity, DeviceId = Utf8(u.DeviceId),
                        HasConfigurationValue = (byte)(u.ConfigurationValue.HasValue ? 1 : 0),
                        ConfigurationValue = u.ConfigurationValue ?? 0,
                        HasAlternateSetting = (byte)(u.AlternateSetting.HasValue ? 1 : 0),
                        AlternateSetting = u.AlternateSetting ?? 0,
                        DetachKernelDriver = u.DetachKernelDriver switch { true => 1, false => -1, null => 0 } };
                    return apply(3, &usb);
                case SerialEndpoint s:
                    var serial = new SerialOptions { Size = (uint)sizeof(SerialOptions), Path = Utf8(s.Path),
                        Baud = s.BaudRate, Bits = s.DataBits, Parity = s.Parity, Stop = s.StopBits, Flow = s.FlowControl,
                        Fd = s.AndroidFd, Vid = s.Vid, Pid = s.Pid, Ring = s.RingCapacity };
                    return apply(4, &serial);
                default: throw new ArgumentException("Unknown endpoint type.", nameof(endpoint));
            }
        }
        catch { if (context.IsAllocated) context.Free(); throw; }
    }
}
