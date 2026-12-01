namespace AllBlue.Hid;

public enum HidBus { Unknown, Usb, Bluetooth, BleHogp }

public sealed record ALLBlueHidInfo(string Id, string Path, ushort Vid, ushort Pid, ushort ReleaseNumber,
    ushort UsagePage, ushort Usage, HidBus BusType, string? SerialNumber, string? Manufacturer, string? Product,
    nuint MaxInputReportLength, nuint MaxOutputReportLength, nuint MaxFeatureReportLength);

public readonly record struct HidInputReport(byte ReportId, byte[] Data);

public sealed class ALLBlueHidException(int status, string message) : IOException(message)
{
    public int Status { get; } = status;
}
