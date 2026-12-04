using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct RetryOptions
{
    internal uint Size, MaxAttempts, DelayMs, TimeoutMs;
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct TypedEndpoint
{
    internal uint Size;
    internal int Kind;
    internal void* Options;
}

[StructLayout(LayoutKind.Sequential)]
internal struct NativeOpenOptions
{
    internal uint Size;
    internal byte Interactive;
    internal nint Control;
}

internal sealed class OpenControl : SafeHandleZeroOrMinusOneIsInvalid
{
    internal unsafe OpenControl(OpenRetry? retry) : base(true)
    {
        RetryOptions options = default;
        if (retry is not null)
        {
            if (retry.MaxAttempts < 1 || retry.Delay < TimeSpan.Zero || retry.Timeout <= TimeSpan.Zero)
                throw new ArgumentOutOfRangeException(nameof(retry));
            options = new() {
                Size = (uint)sizeof(RetryOptions), MaxAttempts = (uint)retry.MaxAttempts,
                DelayMs = OpenChannel.TimeoutMs(retry.Delay), TimeoutMs = OpenChannel.TimeoutMs(retry.Timeout)
            };
        }
        Errors.Check(Native.NewOpenControl(retry is null ? null : &options, out var raw));
        SetHandle(raw);
    }

    internal unsafe nint Open(int kind, void* typed, bool interactive, CancellationToken ct)
    {
        var endpoint = new TypedEndpoint { Size = (uint)sizeof(TypedEndpoint), Kind = kind, Options = typed };
        var options = new NativeOpenOptions { Size = (uint)sizeof(NativeOpenOptions),
            Interactive = (byte)(interactive ? 1 : 0), Control = DangerousGetHandle() };
        Errors.Check(Native.OpenWithOptions(&endpoint, &options, out var channel), ct);
        GC.KeepAlive(this);
        return channel;
    }

    internal void CheckRemaining(CancellationToken ct) => Errors.Check(Native.Remaining(this, out _), ct);

    internal void Cancel() => Native.CancelOpenControl(this);
    protected override bool ReleaseHandle()
    {
        Native.FreeOpenControl(handle);
        return true;
    }
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_open_with_options")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenWithOptions(TypedEndpoint* endpoint, NativeOpenOptions* options, out nint channel);

    [LibraryImport("allblue", EntryPoint = "allblue_open_control_new")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NewOpenControl(RetryOptions* retry, out nint control);
    [LibraryImport("allblue", EntryPoint = "allblue_open_control_remaining")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int Remaining(OpenControl control, out uint milliseconds);
    [LibraryImport("allblue", EntryPoint = "allblue_open_control_cancel")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void CancelOpenControl(OpenControl control);
    [LibraryImport("allblue", EntryPoint = "allblue_open_control_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeOpenControl(nint control);
}
