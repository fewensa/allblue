using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Exceptions;

namespace AllBlue.Interop;

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_channel_disconnect_reason")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    private static partial int GetDisconnectKind(SafeChannelHandle channel, out DisconnectKind kind);

    [LibraryImport("allblue", EntryPoint = "allblue_channel_disconnect_diagnostic")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    private static partial int GetDisconnectDiagnostic(SafeChannelHandle channel);

    internal static DisconnectReason? ReadDisconnectReason(SafeChannelHandle channel)
    {
        Errors.Check(GetDisconnectKind(channel, out var kind));
        if (kind == 0) return null;
        int code = GetDisconnectDiagnostic(channel);
        return code == 0 ? new(kind) : new(kind, (ErrorCode)code, Marshal.PtrToStringUTF8(LastError()));
    }

    [LibraryImport("allblue", EntryPoint = "allblue_custom_sink_disconnect")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int DisconnectSink(nint sink, DisconnectKind kind);
}
