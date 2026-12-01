using System.Runtime.InteropServices;
using AllBlue.Exceptions;

namespace AllBlue.Interop;

internal static class Errors
{
    internal static void Check(int status)
    {
        if (status == 0) return;
        string message = Marshal.PtrToStringUTF8(Native.LastError()) ?? $"ALLBlue error {status}";
        if (status == -4) throw new ALLBlueTimeoutException(message);
        throw new ALLBlueException((ErrorCode)status, message);
    }
}
