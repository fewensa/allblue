namespace AllBlue.Exceptions;

public enum ErrorCode
{
    InvalidArgument = -1, NotFound = -2, Permission = -3, Timeout = -4, Disconnected = -5,
    PacketTooBig = -6, Unsupported = -7, Busy = -8, Io = -9, Internal = -10
}

public class ALLBlueException(ErrorCode code, string message) : IOException(message)
{
    public ErrorCode Code { get; } = code;
}

public sealed class ALLBlueTimeoutException(string message) : TimeoutException(message);
