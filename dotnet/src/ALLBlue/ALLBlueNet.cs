using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using AllBlue.Exceptions;
using AllBlue.Interop;

namespace AllBlue;

public static unsafe class ALLBlueNet
{
    public static IReadOnlyList<NetInterface> Interfaces()
    {
        List<NetInterface> rows = [];
        var context = GCHandle.Alloc(rows);
        try { Errors.Check(Native.NetInterfaces(&Capture, GCHandle.ToIntPtr(context))); }
        catch (EntryPointNotFoundException e) { throw new ALLBlueException(ErrorCode.Unsupported, e.Message); }
        finally { context.Free(); }
        return rows;
    }

    public static ValueTask<IReadOnlyList<NetInterface>> InterfacesAsync(CancellationToken ct = default)
        => new(Task.Run(Interfaces, ct));

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Capture(InterfaceRecord* row, nint context)
    {
        var kind = (uint)row->Kind <= (uint)NetInterfaceKind.Tunnel
            ? row->Kind : NetInterfaceKind.Unknown;
        ((List<NetInterface>)GCHandle.FromIntPtr(context).Target!).Add(
            new(row->Bind.Copy(), row->PrefixLength, kind));
    }
}
