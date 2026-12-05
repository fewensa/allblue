package io.allblue.core;

import io.allblue.core.endpoint.Endpoint;
import java.util.Objects;

/** A host outcome and, for ready target-bearing requests, the resolved endpoint. */
public final class AccessResult {
    private final AccessStatus status;
    private final Endpoint endpoint;

    private final String message;

    public AccessResult(AccessStatus status, Endpoint endpoint) {
        this(status, endpoint, null);
    }

    public AccessResult(AccessStatus status, Endpoint endpoint, String message) {
        this.status = Objects.requireNonNull(status);
        if (status != AccessStatus.READY && endpoint != null)
            throw new IllegalArgumentException("Only a ready Access result may carry a target");
        this.endpoint = endpoint;
        this.message = message;
    }

    public AccessStatus status() { return status; }
    public Endpoint endpoint() { return endpoint; }
    public String message() { return message; }
}
