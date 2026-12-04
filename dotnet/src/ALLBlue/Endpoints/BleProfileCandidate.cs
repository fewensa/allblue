namespace AllBlue.Endpoints;

public enum BleUuidMatchKind { Exact, Prefix, Pattern }
public sealed record BleUuidMatch(BleUuidMatchKind Kind, string Value)
{
    public static BleUuidMatch Exact(string uuid) => new(BleUuidMatchKind.Exact, uuid);
    public static BleUuidMatch Prefix(string prefix) => new(BleUuidMatchKind.Prefix, prefix);
    public static BleUuidMatch Pattern(string pattern) => new(BleUuidMatchKind.Pattern, pattern);
}
public sealed record BleProfileCandidate(BleUuidMatch Service, BleUuidMatch Write,
    BleUuidMatch? Notify = null, BleUuidMatch? Flow = null);
