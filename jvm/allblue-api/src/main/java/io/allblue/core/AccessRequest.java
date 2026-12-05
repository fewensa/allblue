package io.allblue.core;

import io.allblue.core.endpoint.ClassicEndpoint;
import io.allblue.core.endpoint.Endpoint;
import java.time.Duration;
import java.util.Objects;

/** Selects the operation and exact target whose host prerequisites must be evaluated. */
public final class AccessRequest {
    public enum Operation {
        DISCOVER(1), OPEN(2), SELECT(3), PAIR(4), LOCAL_NETWORK(5);
        private final int code;
        Operation(int code) { this.code = code; }
        public int code() { return code; }
    }

    private final Operation operation;
    private final Transport transport;
    private final Endpoint endpoint;
    private final PairingHandler pairingHandler;
    private final Duration pairingTimeout;

    private AccessRequest(Operation operation, Transport transport, Endpoint endpoint) {
        this(operation, transport, endpoint, null, Duration.ofSeconds(30));
    }

    private AccessRequest(Operation operation, Transport transport, Endpoint endpoint,
            PairingHandler pairingHandler, Duration pairingTimeout) {
        this.pairingHandler = pairingHandler;
        this.pairingTimeout = pairingTimeout;
        this.operation = operation;
        this.transport = transport;
        this.endpoint = endpoint;
    }

    private static AccessRequest target(Operation operation, Endpoint endpoint) {
        return new AccessRequest(operation, Objects.requireNonNull(endpoint).transport(), endpoint);
    }

    public static AccessRequest discover(Transport transport) {
        return new AccessRequest(Operation.DISCOVER, Objects.requireNonNull(transport), null);
    }

    /** Check or request host Local Network access without a device target. */
    public static AccessRequest localNetwork() {
        return new AccessRequest(Operation.LOCAL_NETWORK, Transport.ALL, null);
    }

    public static AccessRequest open(Endpoint endpoint) { return target(Operation.OPEN, endpoint); }
    public static AccessRequest select(Endpoint template) { return target(Operation.SELECT, template); }
    public static AccessRequest pair(ClassicEndpoint endpoint) { return target(Operation.PAIR, endpoint); }

    public static AccessRequest pair(ClassicEndpoint endpoint, PairingHandler handler) {
        return pair(endpoint, handler, Duration.ofSeconds(30));
    }

    public static AccessRequest pair(ClassicEndpoint endpoint, PairingHandler handler, Duration timeout) {
        return new AccessRequest(Operation.PAIR, Transport.CLASSIC, Objects.requireNonNull(endpoint),
                Objects.requireNonNull(handler), Objects.requireNonNull(timeout));
    }

    public PairingHandler pairingHandler() { return pairingHandler; }
    public Duration pairingTimeout() { return pairingTimeout; }
    public Operation operation() { return operation; }
    public Transport transport() { return transport; }
    public Endpoint endpoint() { return endpoint; }
}
