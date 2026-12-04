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

    internal ALLBlueChannel Open(Endpoint endpoint)
    {
        ArgumentNullException.ThrowIfNull(endpoint);
        nint channel;
        GCHandle context = default;
        try
        {
            switch (endpoint)
            {
                case TcpEndpoint tcp: channel = OpenTcp(tcp); break;
                case UdpEndpoint udp: channel = OpenUdp(udp); break;
                case BleEndpoint b:
                    FlowOptions flow = default;
                    if (b.CustomFlow != null) flow = FlowParser.Create(b.CustomFlow, out context);
                    var ble = new BleOptions { Size = (uint)sizeof(BleOptions), DeviceId = Utf8(b.DeviceId),
                        Profile = b.Profile, Service = Utf8(b.ServiceUuid), Write = Utf8(b.WriteUuid),
                        Notify = Utf8(b.NotifyUuid), Flow = Utf8(b.FlowUuid), WithResponse = b.WriteWithResponse switch
                        { true => 1, false => 0, null => -1 }, Mode = b.WriteMode, Chunk = b.OverrideChunkSize,
                        Custom = context.IsAllocated ? &flow : null, Timeout = Milliseconds(b.ConnectTimeout), ServiceSelectionOrder = (nuint)b.ServiceSelectionOrder, Ring = b.RingCapacity };
                    Errors.Check(Native.OpenBle(&ble, out channel));
                    break;
                case ClassicEndpoint c:
                    if (c.RfcommChannel is 0 or > 30)
                        throw new ArgumentOutOfRangeException(nameof(c.RfcommChannel));
                    var classic = new ClassicOptions { Size = (uint)sizeof(ClassicOptions), DeviceId = Utf8(c.DeviceId),
                        RfcommChannel = c.RfcommChannel ?? 0, Spp = Utf8(c.SppUuid), Protocol = Utf8(c.MfiProtocol), Secure = (byte)(c.Secure ? 1 : 0),
                        Timeout = Milliseconds(c.ConnectTimeout), OverflowPolicy = (nuint)c.OverflowPolicy, Ring = c.RingCapacity };
                    Errors.Check(Native.OpenClassic(&classic, out channel));
                    break;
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
                    Errors.Check(Native.OpenUsb(&usb, out channel));
                    break;
                case SerialEndpoint s:
                    var serial = new SerialOptions { Size = (uint)sizeof(SerialOptions), Path = Utf8(s.Path),
                        Baud = s.BaudRate, Bits = s.DataBits, Parity = s.Parity, Stop = s.StopBits, Flow = s.FlowControl,
                        Fd = s.AndroidFd, Vid = s.Vid, Pid = s.Pid, Ring = s.RingCapacity };
                    Errors.Check(Native.OpenSerial(&serial, out channel));
                    break;
                default: throw new ArgumentException("Unknown endpoint type.", nameof(endpoint));
            }
        }
        catch { if (context.IsAllocated) context.Free(); throw; }
        var handle = new SafeChannelHandle(channel, context);
        return new ALLBlueChannel(handle) { NetInfo = endpoint is TcpEndpoint ? NetInfoReader.Snapshot(handle) : null };
    }
}
