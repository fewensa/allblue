using AllBlue.Endpoints;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct ExternalGattTable
{
    internal uint Size;
    internal byte ObservesMtu;
    internal delegate* unmanaged[Cdecl]<nint, ProfileInfo*, int> Profile;
    internal delegate* unmanaged[Cdecl]<nint, nint, nint, uint, byte*, nuint, nuint*, int> Read;
    internal delegate* unmanaged[Cdecl]<nint, uint, MtuInfo*, int> Mtu;
}

internal sealed unsafe partial class ExternalDriver
{
    private static ExternalGattTable GattTable(ICustomGattDriver driver) => new() {
        Size = (uint)sizeof(ExternalGattTable), ObservesMtu = (byte)(driver.ObservesMtu ? 1 : 0),
        Profile = &Profile, Read = &Read, Mtu = &Mtu };

    private static void CopyUuid(string? uuid, byte* field)
    {
        if (uuid == null) { *field = 0; return; }
        if (uuid.Length > 36 || uuid.Contains('\0')) throw new ArgumentException("Invalid profile UUID");
        int length = Encoding.ASCII.GetBytes(uuid, new Span<byte>(field, 36));
        field[length] = 0;
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Profile(nint ctx, ProfileInfo* info)
    {
        try
        {
            var profile = ((ICustomGattDriver)From(ctx).Driver).GetProfileInfo();
            CopyUuid(profile.ServiceUuid, info->Service);
            CopyUuid(profile.WriteUuid, info->Write);
            CopyUuid(profile.NotifyUuid, info->Notify);
            CopyUuid(profile.FlowUuid, info->Flow);
            info->WithResponse = profile.WriteWithResponse ? 1 : 0;
            info->Mode = profile.WriteMode;
            return 0;
        }
        catch (Exception ex) { return Status(ex); }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Read(nint ctx, nint service, nint characteristic, uint timeout, byte* data, nuint capacity, nuint* length)
    {
        try
        {
            var value = new Span<byte>(data, checked((int)capacity));
            int n = ((ICustomGattDriver)From(ctx).Driver).ReadCharacteristic(Marshal.PtrToStringUTF8(characteristic)!,
                Marshal.PtrToStringUTF8(service), TimeSpan.FromMilliseconds(timeout), value);
            if ((uint)n > (uint)value.Length) throw new ArgumentOutOfRangeException(nameof(length));
            *length = (nuint)n;
            return 0;
        }
        catch (Exception ex) { return Status(ex); }
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static int Mtu(nint ctx, uint peer, MtuInfo* info)
    {
        try
        {
            var mtu = ((ICustomGattDriver)From(ctx).Driver).GetMtu(peer == 0 ? null : peer);
            *info = new() { AttMtu = mtu.AttMtu ?? 0, MaxWritePayload = mtu.MaxWritePayload ?? 0,
                PeerLimit = mtu.PeerLimit ?? 0, EffectivePayload = mtu.EffectivePayload ?? 0 };
            return 0;
        }
        catch (Exception ex) { return Status(ex); }
    }
}
