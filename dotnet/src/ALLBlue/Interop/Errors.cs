using System.Runtime.InteropServices;
using AllBlue.Exceptions;

namespace AllBlue.Interop;

internal static class Errors
{
    internal static void Check(int status, CancellationToken token = default)
    {
        if (status == 0) return;
        string message = Marshal.PtrToStringUTF8(Native.LastError()) ?? $"ALLBlue error {status}";
        Throw(status, message, token);
    }

    internal static void Throw(int status, string message, CancellationToken token)
    {
        if (status == (int)ErrorCode.Cancelled) throw new ALLBlueOperationCanceledException(message, token);
        if (status == (int)ErrorCode.Timeout) throw new ALLBlueTimeoutException(message);
        throw new ALLBlueException((ErrorCode)status, message);
    }
}
