using AllBlue.Exceptions;

namespace AllBlue.Endpoints;

public enum DriverOwnership { Borrowed, Transferred }
public enum DriverFraming { Stream, Datagram }

public sealed record CustomEndpoint(ICustomDriver Driver, DriverOwnership Ownership = DriverOwnership.Borrowed,
    WriteMode WriteMode = WriteMode.Default) : Endpoint;

public readonly record struct DriverWriteResult(nuint ConfirmedBytes, ErrorCode? Error = null, bool DeliveryUnknown = false);

public interface ICustomDriver
{
    DriverFraming Framing => DriverFraming.Stream;
    WriteConfirmation Confirmation => WriteConfirmation.DriverAccepted;
    bool ObservesSubmission => false;
    nuint MaxPacketSize { get; }
    bool IsWriteReady => true;
    void Attach(CustomSink sink);
    void Detach(CustomSink sink);
    DriverWriteResult WritePacket(ReadOnlySpan<byte> packet, CustomWriteContext write);
    void Close();
}
