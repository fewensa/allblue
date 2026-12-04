package io.allblue.core.endpoint;

import io.allblue.core.*;
import java.util.Objects;
import java.time.Duration;

public final class ClassicEndpoint implements Endpoint {
    private final String deviceId;
    private final String sppUuid;
    private final Integer rfcommChannel;
    private final String mfiProtocol;
    private final boolean secure;
    private final Duration connectTimeout;
    private final OverflowPolicy overflowPolicy;
    private final int ringCapacity;

    private ClassicEndpoint(Builder builder) {
        deviceId = Objects.requireNonNull(builder.deviceId);
        sppUuid = builder.sppUuid;
        rfcommChannel = builder.rfcommChannel;
        if (rfcommChannel != null && (rfcommChannel < 1 || rfcommChannel > 30)) {
            throw new IllegalArgumentException("rfcommChannel must be 1 through 30");
        }
        mfiProtocol = builder.mfiProtocol;
        secure = builder.secure;
        connectTimeout = Objects.requireNonNull(builder.connectTimeout);
        overflowPolicy = Objects.requireNonNull(builder.overflowPolicy);
        ringCapacity = builder.ringCapacity;
        if (ringCapacity < 0) throw new IllegalArgumentException("ringCapacity");
    }

    public Transport transport() { return Transport.CLASSIC; }
    public String deviceId() { return deviceId; }
    public Integer rfcommChannel() { return rfcommChannel; }
    public String sppUuid() { return sppUuid; }
    public String mfiProtocol() { return mfiProtocol; }
    public boolean secure() { return secure; }
    public Duration connectTimeout() { return connectTimeout; }
    public OverflowPolicy overflowPolicy() { return overflowPolicy; }
    public int ringCapacity() { return ringCapacity; }

    public static Builder builder(String deviceId) { return new Builder(deviceId); }

    public static final class Builder {
        private final String deviceId;
        private String sppUuid;
        private Integer rfcommChannel;
        private String mfiProtocol;
        private boolean secure = true;
        private Duration connectTimeout = Duration.ZERO;
        private OverflowPolicy overflowPolicy = OverflowPolicy.DEFAULT;
        private int ringCapacity;

        private Builder(String deviceId) {
            this.deviceId = deviceId;
        }

        public Builder rfcommChannel(Integer value) { rfcommChannel = value; return this; }
        public Builder sppUuid(String value) { sppUuid = value; return this; }
        public Builder mfiProtocol(String value) { mfiProtocol = value; return this; }
        public Builder secure(boolean value) { secure = value; return this; }
        public Builder connectTimeout(Duration value) { connectTimeout = value; return this; }
        public Builder overflowPolicy(OverflowPolicy value) { overflowPolicy = value; return this; }
        public Builder readBufferCapacity(int value) { return ringCapacity(value); }
        public Builder ringCapacity(int value) { ringCapacity = value; return this; }
        public ClassicEndpoint build() { return new ClassicEndpoint(this); }
    }
}
