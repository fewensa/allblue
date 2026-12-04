namespace AllBlue.Endpoints;

public abstract record Endpoint
{
    public nuint RingCapacity { get; init; }
}

public enum BleServiceSelectionOrder { Auto, DeclarationOrder }
public enum ZeroLengthInPolicy { Ignore, EmitEmptyPacket, CloseStream }
public enum OverflowPolicy { Default, Block, DropOldest, DropNewest }
public enum BleProfile { Auto, IvtFf00, FscUart, Custom = 1000 }
public enum UsbBackend { Auto, UsbPrint, WinUsb, Libusb }
public enum SerialParity : byte { None, Odd, Even }
public enum SerialStopBits : byte { One = 1, Two }
public enum SerialFlowControl : byte { None, RtsCts, XonXoff }

public sealed record BleEndpoint(string DeviceId, BleProfile Profile = BleProfile.Auto,
    string? ServiceUuid = null, string? WriteUuid = null, string? NotifyUuid = null,
    string? FlowUuid = null, bool? WriteWithResponse = null, WriteMode WriteMode = WriteMode.Default,
    nuint OverrideChunkSize = 0, CustomFlowConfig? CustomFlow = null, TimeSpan ConnectTimeout = default) : Endpoint
{
    public ushort? PreferredMtu { get; init; }
    public TimeSpan WriteStallTimeout { get; init; }
    public bool IvtFallbackOnCreditTimeout { get; init; }
    public IReadOnlyList<BleProfileCandidate> ProfileCandidates { get; init; } = [];
    public TimeSpan InterChunkDelay { get; init; }
    public BleServiceSelectionOrder ServiceSelectionOrder { get; init; }
}

public sealed record ClassicEndpoint(string DeviceId, string? SppUuid = null, string? MfiProtocol = null,
    bool Secure = true, TimeSpan ConnectTimeout = default) : Endpoint
{
    public byte? RfcommChannel { get; init; }
    public OverflowPolicy OverflowPolicy { get; init; }
    public nuint ReadBufferCapacity { get => RingCapacity; init => RingCapacity = value; }
}

public sealed record UsbEndpoint(ushort Vid, ushort Pid, string? SerialNumber = null,
    int InterfaceNumber = -1, int InEndpoint = -1, int OutEndpoint = -1, UsbBackend Backend = UsbBackend.Auto,
    int AndroidFd = -1, TimeSpan OpenTimeout = default) : Endpoint
{
    public string? DeviceId { get; init; }
    public ZeroLengthInPolicy ZeroLengthInPolicy { get; init; }
    public byte? ConfigurationValue { get; init; }
    public byte? AlternateSetting { get; init; }
    public bool? DetachKernelDriver { get; init; }
}

public sealed record SerialEndpoint(string Path, uint BaudRate = 115200, byte DataBits = 8,
    SerialParity Parity = SerialParity.None, SerialStopBits StopBits = SerialStopBits.One,
    SerialFlowControl FlowControl = SerialFlowControl.None, int AndroidFd = -1, ushort Vid = 0, ushort Pid = 0) : Endpoint;
