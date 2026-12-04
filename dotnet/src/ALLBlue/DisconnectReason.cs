using AllBlue.Exceptions;

namespace AllBlue;

public enum DisconnectKind
{
    LocalClose = 1, DeviceRemoved, BluetoothLinkLost, NetworkLost, PeerClosed, TransportError, Unknown
}

public sealed record DisconnectReason(DisconnectKind Kind, ErrorCode? DiagnosticCode = null, string? Message = null);

public sealed partial class ALLBlueChannel
{
    /// <summary>The first observed terminal cause, retained after disposal.</summary>
    public DisconnectReason? DisconnectReason => handle.DisconnectReason;
}
