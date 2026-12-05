using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Endpoints;
using AllBlue.Exceptions;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct NativeAccessRequest
{
    internal uint Size;
    internal AccessOperation Operation;
    internal Transport Transport;
    internal TypedEndpoint* Endpoint;
    internal nint Control;
}

internal static unsafe class AccessInterop
{
    internal static AccessResult Evaluate(AccessRequest request, bool interactive, TimeSpan? timeout, CancellationToken ct)
    {
        ArgumentNullException.ThrowIfNull(request);
        if (ct.IsCancellationRequested) return new(AccessStatus.Cancelled);
        using var control = new OpenControl(timeout is null ? null : new OpenRetry(1, TimeSpan.Zero, timeout.Value));
        using var cancellation = ct.Register(control.Cancel);
        var result = Evaluate(request, interactive, control, null);
        if (!ct.IsCancellationRequested) return result;
        result.Dispose();
        return new(AccessStatus.Cancelled);
    }

    internal static AccessResult EvaluatePairing(AccessRequest request, PairingDialogHandle dialog)
        => Evaluate(request, true, null, dialog);

    private static AccessResult Evaluate(AccessRequest request, bool interactive, OpenControl? control,
        PairingDialogHandle? dialog)
    {
        var endpoint = request.Endpoint;
        if (endpoint is null) return Call(request, interactive, control, dialog, 0, null);
        if (endpoint is CustomEndpoint) return new(AccessStatus.Unsupported);
        using var scope = new OpenChannel();
        var result = scope.WithEndpoint(endpoint, (kind, typed) => Call(request, interactive, control, dialog, kind, typed),
            out var flow);
        if (flow.IsAllocated) flow.Free();
        return result;
    }

    private static AccessResult Call(AccessRequest request, bool interactive, OpenControl? control,
        PairingDialogHandle? dialog, int kind, void* options)
    {
        var input = new TypedEndpoint { Size = (uint)sizeof(TypedEndpoint), Kind = kind, Options = options };
        var native = new NativeAccessRequest {
            Size = (uint)sizeof(NativeAccessRequest), Operation = request.Operation, Transport = request.Transport,
            Endpoint = options == null ? null : &input, Control = control?.DangerousGetHandle() ?? 0
        };
        nint raw;
        int code = dialog is not null ? Native.RequestAccessWithPairingDialog(&native, dialog, out raw)
            : interactive ? Native.RequestAccess(&native, out raw) : Native.AccessStatus(&native, out raw);
        if (dialog is not null && code == (int)ErrorCode.Unsupported) return new(AccessStatus.Unsupported);
        GC.KeepAlive(control);
        Errors.Check(code);
        if (raw == 0) throw new InvalidDataException("Missing native access result.");
        try
        {
            var value = Native.AccessResultStatus(raw);
            var status = Enum.IsDefined(value) ? value : AccessStatus.Unknown;
            var target = Native.AccessResultEndpoint(raw);
            var message = Native.ReadAccessResultMessage(raw);
            if (status != AccessStatus.Ready || target == null) return new(status) { Message = message };
            if (request.Endpoint is null || target->Kind != kind || target->Options == null)
                throw new InvalidDataException("Invalid native access endpoint.");
            return Resolve(status, request.Endpoint, target->Options);
        }
        finally { Native.FreeAccessResult(raw); }
    }

    private static AccessResult Resolve(AccessStatus status, Endpoint original, void* options)
    {
        SafeFileHandle? descriptor = null;
        try
        {
            Endpoint target;
            switch (original)
            {
                case UsbEndpoint usb:
                    var usbOptions = (UsbOptions*)options;
                    descriptor = Duplicate(usbOptions->Fd);
                    target = usb with { DeviceId = Marshal.PtrToStringUTF8(usbOptions->DeviceId),
                        AndroidFd = descriptor?.DangerousGetHandle().ToInt32() ?? -1 };
                    break;
                case SerialEndpoint serial:
                    var serialOptions = (SerialOptions*)options;
                    descriptor = Duplicate(serialOptions->Fd);
                    target = serial with { Path = Marshal.PtrToStringUTF8(serialOptions->Path)!,
                        AndroidFd = descriptor?.DangerousGetHandle().ToInt32() ?? -1 };
                    break;
                case BleEndpoint ble:
                    target = ble with { DeviceId = Marshal.PtrToStringUTF8(((BleOptions*)options)->DeviceId)! };
                    break;
                case ClassicEndpoint classic:
                    var classicOptions = (ClassicOptions*)options;
                    target = classic with { DeviceId = Marshal.PtrToStringUTF8(classicOptions->DeviceId)!,
                        MfiProtocol = Marshal.PtrToStringUTF8(classicOptions->Protocol) };
                    break;
                default:
                    target = original;
                    break;
            }
            return new(status, target) { Descriptor = descriptor };
        }
        catch
        {
            descriptor?.Dispose();
            throw;
        }
    }

    private static SafeFileHandle? Duplicate(int native)
    {
        if (native < 0) return null;
        if (!OperatingSystem.IsLinux() && !OperatingSystem.IsAndroid())
            throw new PlatformNotSupportedException("This host has no transferable access descriptor.");
        const int duplicateCloseOnExec = 1030; // Linux F_DUPFD_CLOEXEC.
        int fd = Native.DuplicateAccessDescriptor(native, duplicateCloseOnExec, 3);
        if (fd < 0) throw new IOException($"Could not duplicate access descriptor: {Marshal.GetLastPInvokeErrorMessage()}");
        return new SafeFileHandle(fd, ownsHandle: true);
    }

}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_supported_transports")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    private static partial uint SupportedTransports();

    internal static uint SupportedTransportMask()
    {
        try { return SupportedTransports(); }
        catch (EntryPointNotFoundException) { return 0; }
    }

    [LibraryImport("allblue", EntryPoint = "allblue_access_result_message")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    private static partial nint AccessResultMessage(nint result);

    internal static string? ReadAccessResultMessage(nint result)
    {
        try { return Marshal.PtrToStringUTF8(AccessResultMessage(result)); }
        catch (EntryPointNotFoundException) { return null; }
    }

    [LibraryImport("libc", EntryPoint = "fcntl", SetLastError = true)]
    internal static partial int DuplicateAccessDescriptor(int fd, int command, int start);

    [LibraryImport("allblue", EntryPoint = "allblue_access_status")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int AccessStatus(NativeAccessRequest* request, out nint result);

    [LibraryImport("allblue", EntryPoint = "allblue_request_access")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int RequestAccess(NativeAccessRequest* request, out nint result);

    [LibraryImport("allblue", EntryPoint = "allblue_access_result_status")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial AccessStatus AccessResultStatus(nint result);

    [LibraryImport("allblue", EntryPoint = "allblue_access_result_endpoint")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial TypedEndpoint* AccessResultEndpoint(nint result);

    [LibraryImport("allblue", EntryPoint = "allblue_access_result_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreeAccessResult(nint result);
}
