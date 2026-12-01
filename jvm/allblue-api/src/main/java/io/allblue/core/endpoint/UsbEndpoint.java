package io.allblue.core.endpoint;

import io.allblue.core.*;
import java.util.Objects;
import java.time.Duration;

public final class UsbEndpoint implements Endpoint {
    public enum Backend { AUTO, USBPRINT, WINUSB, LIBUSB }
    private final int vid;
    private final int pid;
    private final String serialNumber;
    private final int interfaceNumber;
    private final int inEndpoint;
    private final int outEndpoint;
    private final Backend backend;
    private final Duration openTimeout;
    private final int ringCapacity;

    private UsbEndpoint(Builder builder) {
        vid = builder.vid;
        pid = builder.pid;
        serialNumber = builder.serialNumber;
        interfaceNumber = builder.interfaceNumber;
        inEndpoint = builder.inEndpoint;
        outEndpoint = builder.outEndpoint;
        backend = Objects.requireNonNull(builder.backend);
        openTimeout = Objects.requireNonNull(builder.openTimeout);
        ringCapacity = builder.ringCapacity;
        if (vid < 0 || vid > 65535) throw new IllegalArgumentException("vid");
        if (pid < 0 || pid > 65535) throw new IllegalArgumentException("pid");
        if (ringCapacity < 0) throw new IllegalArgumentException("ringCapacity");
    }

    public Transport transport() { return Transport.USB; }
    public int vid() { return vid; }
    public int pid() { return pid; }
    public String serialNumber() { return serialNumber; }
    public int interfaceNumber() { return interfaceNumber; }
    public int inEndpoint() { return inEndpoint; }
    public int outEndpoint() { return outEndpoint; }
    public Backend backend() { return backend; }
    public Duration openTimeout() { return openTimeout; }
    public int ringCapacity() { return ringCapacity; }

    public static Builder builder(int vid, int pid) { return new Builder(vid, pid); }

    public static final class Builder {
        private final int vid;
        private final int pid;
        private String serialNumber;
        private int interfaceNumber = -1;
        private int inEndpoint = -1;
        private int outEndpoint = -1;
        private Backend backend = Backend.AUTO;
        private Duration openTimeout = Duration.ZERO;
        private int ringCapacity;

        private Builder(int vid, int pid) {
            this.vid = vid;
            this.pid = pid;
        }

        public Builder serialNumber(String value) { serialNumber = value; return this; }
        public Builder interfaceNumber(int value) { interfaceNumber = value; return this; }
        public Builder inEndpoint(int value) { inEndpoint = value; return this; }
        public Builder outEndpoint(int value) { outEndpoint = value; return this; }
        public Builder backend(Backend value) { backend = value; return this; }
        public Builder openTimeout(Duration value) { openTimeout = value; return this; }
        public Builder ringCapacity(int value) { ringCapacity = value; return this; }
        public UsbEndpoint build() { return new UsbEndpoint(this); }
    }
}
