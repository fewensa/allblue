namespace AllBlue.Exceptions;

public enum ErrorCode
{
    InvalidArgument = -1, NotFound = -2, Permission = -3, Timeout = -4, Disconnected = -5,
    PacketTooBig = -6, Unsupported = -7, Busy = -8, Io = -9, Internal = -10, Cancelled = -11
}

public enum ALLBlueErrorCode
{
    InvalidArgument = ErrorCode.InvalidArgument, NotFound = ErrorCode.NotFound,
    Permission = ErrorCode.Permission, Timeout = ErrorCode.Timeout, Disconnected = ErrorCode.Disconnected,
    PacketTooBig = ErrorCode.PacketTooBig, Unsupported = ErrorCode.Unsupported, Busy = ErrorCode.Busy,
    Io = ErrorCode.Io, Internal = ErrorCode.Internal, Cancelled = ErrorCode.Cancelled
}

public class ALLBlueException(ErrorCode code, string message) : IOException(message)
{
    public ErrorCode Code { get; } = code;
}

public sealed class ALLBlueOperationCanceledException(string message, CancellationToken token)
    : OperationCanceledException(message, token)
{
    public ALLBlueErrorCode Code => ALLBlueErrorCode.Cancelled;
}

public sealed class ALLBlueTimeoutException(string message) : TimeoutException(message);
