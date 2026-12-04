package io.allblue.core;

import io.allblue.core.endpoint.ClassicEndpoint;
import io.allblue.core.endpoint.Endpoint;
import java.util.Objects;

/** Selects the operation and exact target whose host prerequisites must be evaluated. */
public final class AccessRequest {
    public enum Operation {
        DISCOVER(1), OPEN(2), SELECT(3), PAIR(4);
        private final int code;
        Operation(int code) { this.code = code; }
        public int code() { return code; }
    }

    private final Operation operation;
    private final Transport transport;
    private final Endpoint endpoint;

    private AccessRequest(Operation operation, Transport transport, Endpoint endpoint) {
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

    public static AccessRequest open(Endpoint endpoint) { return target(Operation.OPEN, endpoint); }
    public static AccessRequest select(Endpoint template) { return target(Operation.SELECT, template); }
    public static AccessRequest pair(ClassicEndpoint endpoint) { return target(Operation.PAIR, endpoint); }

    public Operation operation() { return operation; }
    public Transport transport() { return transport; }
    public Endpoint endpoint() { return endpoint; }
}
