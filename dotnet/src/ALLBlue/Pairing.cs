namespace AllBlue;

public enum PairingKind { RequestPin = 1, Confirm, DisplayPin }

/// <summary>A challenge for the device identified by the native pairing host.</summary>
public sealed record PairingPrompt(PairingKind Kind, string DeviceId, uint? Passkey, string? DisplayPin);

public readonly struct PairingReply
{
    internal int Decision { get; }
    internal string? PinValue { get; }

    private PairingReply(int decision, string? pin = null) => (Decision, PinValue) = (decision, pin);

    public static PairingReply Reject => new(0);
    public static PairingReply Accept => new(1);
    public static PairingReply Pin(string pin) => new(2, pin);
    public static PairingReply Cancel => new(-11);
}

/// <summary>Handles a single request's challenge off the calling thread.</summary>
public delegate ValueTask<PairingReply> PairingHandler(PairingPrompt prompt, CancellationToken cancellationToken);
