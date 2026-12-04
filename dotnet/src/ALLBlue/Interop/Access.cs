using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Endpoints;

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
        var endpoint = request.Endpoint;
        if (endpoint is null) return Call(request, interactive, control, 0, null);
        if (endpoint is CustomEndpoint) return new(AccessStatus.Unsupported);
        using var scope = new OpenChannel();
        var result = scope.WithEndpoint(endpoint, (kind, typed) => Call(request, interactive, control, kind, typed),
            out var flow);
        if (flow.IsAllocated) flow.Free();
        return ct.IsCancellationRequested ? new(AccessStatus.Cancelled) : result;
    }

    private static AccessResult Call(AccessRequest request, bool interactive, OpenControl control, int kind, void* options)
    {
        var input = new TypedEndpoint { Size = (uint)sizeof(TypedEndpoint), Kind = kind, Options = options };
        var native = new NativeAccessRequest {
            Size = (uint)sizeof(NativeAccessRequest), Operation = request.Operation, Transport = request.Transport,
            Endpoint = options == null ? null : &input, Control = control.DangerousGetHandle()
        };
        int code = interactive ? Native.RequestAccess(&native, out var raw) : Native.AccessStatus(&native, out raw);
        GC.KeepAlive(control);
        Errors.Check(code);
        if (raw == 0) throw new InvalidDataException("Missing native access result.");
        try
        {
            var value = Native.AccessResultStatus(raw);
            var status = Enum.IsDefined(value) ? value : AccessStatus.Unknown;
            var target = Native.AccessResultEndpoint(raw);
            if (status != AccessStatus.Ready || target == null) return new(status);
            if (request.Endpoint is null || target->Kind != kind || target->Options == null)
                throw new InvalidDataException("Invalid native access endpoint.");
            return new(status, Resolve(request.Endpoint, target->Options));
        }
        finally { Native.FreeAccessResult(raw); }
    }

    private static Endpoint Resolve(Endpoint original, void* options) => original switch
    {
        BleEndpoint e => e with { DeviceId = Marshal.PtrToStringUTF8(((BleOptions*)options)->DeviceId)! },
        ClassicEndpoint e => e with {
            DeviceId = Marshal.PtrToStringUTF8(((ClassicOptions*)options)->DeviceId)!,
            MfiProtocol = Marshal.PtrToStringUTF8(((ClassicOptions*)options)->Protocol)
        },
        UsbEndpoint e => e with { DeviceId = Marshal.PtrToStringUTF8(((UsbOptions*)options)->DeviceId) },
        SerialEndpoint e => e with { Path = Marshal.PtrToStringUTF8(((SerialOptions*)options)->Path)! },
        _ => original
    };
}

internal static unsafe partial class Native
{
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
