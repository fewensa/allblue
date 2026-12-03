package io.allblue.core;

import java.util.*;

public final class NetDetail implements DeviceDetail {
    private final String host;
    private final int port;
    private final NetProtocol protocol;
    private final NetworkBinding binding;
    private final String hostname;
    private final String serviceType;
    private final List<TxtRecord> txtRecords;
    private final byte[] rawProbeResponse;

    private final String serviceInstanceName;

    public NetDetail(String host,
            int port,
            NetProtocol protocol,
            NetworkBinding binding,
            String hostname,
            String serviceType,
            List<TxtRecord> txtRecords,
            byte[] rawProbeResponse) {
        this(host, port, protocol, binding, hostname, serviceType, txtRecords, rawProbeResponse, null);
    }

    public NetDetail(String host,
            int port,
            NetProtocol protocol,
            NetworkBinding binding,
            String hostname,
            String serviceType,
            List<TxtRecord> txtRecords,
            byte[] rawProbeResponse,
            String serviceInstanceName) {
        this.serviceInstanceName = serviceInstanceName;

        this.host = host;
        this.port = port;
        this.protocol = protocol;
        this.binding = binding;
        this.hostname = hostname;
        this.serviceType = serviceType;
        this.txtRecords = Collections.unmodifiableList(new ArrayList<>(txtRecords));
        this.rawProbeResponse = rawProbeResponse.clone();
    }

    public String serviceInstanceName() { return serviceInstanceName; }
    public String host() { return host; }
    public int port() { return port; }
    public NetProtocol protocol() { return protocol; }
    public NetworkBinding binding() { return binding; }
    public String hostname() { return hostname; }
    public String serviceType() { return serviceType; }
    public List<TxtRecord> txtRecords() { return txtRecords; }
    public byte[] rawProbeResponse() { return rawProbeResponse.clone(); }

    public static final class TxtRecord {
        private final String key;
        private final byte[] value;
        public TxtRecord(String key, byte[] value) { this.key = key; this.value = value.clone(); }
        public String key() { return key; }
        public byte[] value() { return value.clone(); }
    }
}
