using AllBlue.Endpoints;

namespace AllBlue;

public enum Transport { All, Ble, Classic, Usb, Serial, Net }
public enum ConnectionState { Connecting, Connected, Disconnecting, Disconnected }
public enum WriteMode { Default, SinglePacket, Chunked, IvtFf03, CustomFlow = 1000 }
public readonly record struct FlowDecision(int CreditDelta, int NewMtu);
public delegate FlowDecision CustomFlowParser(ReadOnlySpan<byte> packet);
public sealed record CustomFlowConfig(uint InitialCredits, uint InitialMtu, CustomFlowParser ParsePacket);

public abstract record DeviceDetail
{
    public sealed record BleDetail(short Rssi, bool Connectable, IReadOnlyList<string> ServiceUuids,
        IReadOnlyList<(ushort CompanyId, byte[] Data)> ManufacturerData) : DeviceDetail
    {
        public string? LocalName { get; init; }
        public string? Address { get; init; }
        public short? TxPowerDbm { get; init; }
        public IReadOnlyDictionary<string, ReadOnlyMemory<byte>> ServiceData { get; init; }
            = System.Collections.Immutable.ImmutableDictionary<string, ReadOnlyMemory<byte>>.Empty;
    }
    public sealed record ClassicDetail(bool Paired, short? Rssi, IReadOnlyList<string> SppUuids,
        IReadOnlyList<string> MfiProtocols) : DeviceDetail;
    public sealed record UsbDetail(ushort Vid, ushort Pid, string? SerialNumber, int InterfaceNumber) : DeviceDetail;
    public sealed record SerialDetail(string Path, ushort? Vid, ushort? Pid, string? SerialNumber) : DeviceDetail;
}

public sealed record ALLBlueDevice(string Id, string? Name, Transport Transport, DeviceDetail Detail)
{
    public Endpoint ToEndpoint() => Detail switch
    {
        NetDetail net when net.Protocol == NetProtocol.Tcp => new TcpEndpoint(net.Host, net.Port, net.Binding),
        NetDetail net => new UdpEndpoint(net.Host, net.Port, net.Binding),
        DeviceDetail.BleDetail => new BleEndpoint(Id),
        DeviceDetail.ClassicDetail classic => new ClassicEndpoint(Id, classic.SppUuids.FirstOrDefault(),
            classic.MfiProtocols.FirstOrDefault()),
        DeviceDetail.UsbDetail usb => new UsbEndpoint(usb.Vid, usb.Pid, usb.SerialNumber, usb.InterfaceNumber) { DeviceId = Id },
        DeviceDetail.SerialDetail port => new SerialEndpoint(port.Path, Vid: port.Vid ?? 0, Pid: port.Pid ?? 0),
        _ => throw new NotSupportedException()
    };
}
