namespace AllBlue;

/// <summary>A total open budget covering preparation, attempts and waits.</summary>
public sealed record OpenRetry(int MaxAttempts, TimeSpan Delay, TimeSpan Timeout);
