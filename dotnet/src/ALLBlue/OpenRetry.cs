namespace AllBlue;

/// <summary>A total open budget covering preparation, attempts and waits.</summary>
public sealed record OpenRetry(int MaxAttempts, TimeSpan Delay, TimeSpan Timeout);

/// <summary>Interaction permission and optional retry budget for one open operation.</summary>
public sealed record OpenOptions(bool Interactive = false, OpenRetry? Retry = null);
