using System.Runtime.InteropServices;

namespace AllBlue.Hid.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct HidInfo
{
    internal uint Size;
    internal nint Id, Path;
    internal ushort Vid, Pid, Release, Page, Usage;
    internal HidBus Bus;
    internal nint Serial, Manufacturer, Product;
    internal nuint Input, Output, Feature;

    internal readonly ALLBlueHidInfo Copy() => new(Marshal.PtrToStringUTF8(Id)!, Marshal.PtrToStringUTF8(Path)!,
        Vid, Pid, Release, Page, Usage, Bus, Marshal.PtrToStringUTF8(Serial), Marshal.PtrToStringUTF8(Manufacturer),
        Marshal.PtrToStringUTF8(Product), Input, Output, Feature);
}

[StructLayout(LayoutKind.Sequential)]
internal unsafe struct HidDriver
{
    internal uint Size;
    internal nint Context;
    internal delegate* unmanaged[Cdecl]<nint, nint, void> Bind;
    internal delegate* unmanaged[Cdecl]<nint, byte, byte*, nuint, nuint*, int> Write;
    internal delegate* unmanaged[Cdecl]<nint, byte, byte*, nuint, int> Send;
    internal delegate* unmanaged[Cdecl]<nint, byte, byte*, nuint, nuint*, int> Get;
    internal delegate* unmanaged[Cdecl]<nint, void> Destroy;
}
