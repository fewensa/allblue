using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Hid.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct RetryOptions
{
    internal uint Size, MaxAttempts, DelayMs, TimeoutMs;
}

internal sealed class OpenControl : SafeHandleZeroOrMinusOneIsInvalid
{
    internal unsafe OpenControl(HidOpenRetry retry) : base(true)
    {
        if (retry.MaxAttempts < 1 || retry.Delay < TimeSpan.Zero || retry.Timeout <= TimeSpan.Zero)
            throw new ArgumentOutOfRangeException(nameof(retry));
        var options = new RetryOptions
        {
            Size = (uint)sizeof(RetryOptions), MaxAttempts = (uint)retry.MaxAttempts,
            DelayMs = Milliseconds(retry.Delay), TimeoutMs = Milliseconds(retry.Timeout)
        };
        Errors.Check(Native.NewOpenControl(&options, out var raw));
        SetHandle(raw);
    }

    private static uint Milliseconds(TimeSpan time)
    {
        var value = Math.Ceiling(time.TotalMilliseconds);
        if (value > uint.MaxValue) throw new ArgumentOutOfRangeException(nameof(time));
        return (uint)value;
    }

    internal void Cancel() => Native.CancelOpenControl(this);

    protected override bool ReleaseHandle()
    {
        Native.FreeOpenControl(handle);
        return true;
    }
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_open_control_new")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NewOpenControl(RetryOptions* retry, out nint control);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_open_control_cancel")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void CancelOpenControl(OpenControl control);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_open_control_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeOpenControl(nint control);

    [LibraryImport("allblue_hid", EntryPoint = "allblue_hid_open_with_control", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int OpenWithControl(string id, OpenControl control, out nint device);
}
