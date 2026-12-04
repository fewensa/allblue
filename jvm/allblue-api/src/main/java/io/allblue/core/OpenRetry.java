package io.allblue.core;

import java.time.Duration;
import java.util.Objects;

/** One total timeout for access preparation, physical attempts and retry waits. */
public final class OpenRetry {
    private static final long MAX = 0xffff_ffffL;
    private static final Duration MAX_DURATION = Duration.ofMillis(MAX);
    private final long maxAttempts;
    private final Duration delay;
    private final Duration timeout;

    public OpenRetry(long maxAttempts, Duration delay, Duration timeout) {
        this.delay = Objects.requireNonNull(delay);
        this.timeout = Objects.requireNonNull(timeout);
        if (maxAttempts < 1 || maxAttempts > MAX || delay.isNegative() ||
                delay.compareTo(MAX_DURATION) > 0 || timeout.isZero() || timeout.isNegative() ||
                timeout.compareTo(MAX_DURATION) > 0) {
            throw new ALLBlueException.InvalidArgument("Invalid open retry attempts, delay or timeout");
        }
        this.maxAttempts = maxAttempts;
    }

    public long maxAttempts() { return maxAttempts; }
    public Duration delay() { return delay; }
    public Duration timeout() { return timeout; }
}
