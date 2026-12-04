using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Interop;

namespace AllBlue;

/// <summary>TCP socket endpoints observed after connect. Missing observations are null.</summary>
public sealed record NetInfo(string? LocalIp, ushort? LocalPort, string? RemoteIp, ushort? RemotePort,
    uint? LocalScopeId, uint? RemoteScopeId);

internal static unsafe partial class NetInfoReader
{
    [StructLayout(LayoutKind.Sequential)]
    private struct Raw
    {
        internal fixed byte LocalIp[46];
        internal fixed byte RemoteIp[46];
        internal ushort LocalPort, RemotePort;
        internal uint LocalScopeId, RemoteScopeId;
    }

    [LibraryImport("allblue", EntryPoint = "allblue_channel_net_info")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    private static partial int Read(SafeChannelHandle channel, Raw* result);

    internal static NetInfo? Snapshot(SafeChannelHandle channel)
    {
        Raw raw = default;
        try { Errors.Check(Read(channel, &raw)); }
        catch (EntryPointNotFoundException) { return null; }
        string? local = raw.LocalIp[0] == 0 ? null : Marshal.PtrToStringUTF8((nint)raw.LocalIp);
        string? remote = raw.RemoteIp[0] == 0 ? null : Marshal.PtrToStringUTF8((nint)raw.RemoteIp);
        return new(local, local == null ? null : raw.LocalPort, remote, remote == null ? null : raw.RemotePort,
            raw.LocalScopeId == 0 ? null : raw.LocalScopeId, raw.RemoteScopeId == 0 ? null : raw.RemoteScopeId);
    }
}
