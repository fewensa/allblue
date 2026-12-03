package io.allblue.core.endpoint;

import io.allblue.core.*;
import java.util.Objects;
import java.time.Duration;

public final class UsbEndpoint implements Endpoint {
    public enum Backend { AUTO, USBPRINT, WINUSB, LIBUSB }
    private final int vid;
    private final int pid;
    private final String deviceId;
    private final Integer configurationValue, alternateSetting;
    private final Boolean detachKernelDriver;
    private final String serialNumber;
    private final int interfaceNumber;
    private final int inEndpoint;
    private final int outEndpoint;
    private final Backend backend;
    private final Duration openTimeout;
    private final int androidFd;
    private final ZeroLengthInPolicy zeroLengthInPolicy;
    private final int ringCapacity;

    private UsbEndpoint(Builder builder) {
        deviceId = builder.deviceId;
        configurationValue = optionalByte(builder.configurationValue);
        alternateSetting = optionalByte(builder.alternateSetting);
        detachKernelDriver = builder.detachKernelDriver;
        vid = builder.vid;
        pid = builder.pid;
        serialNumber = builder.serialNumber;
        interfaceNumber = builder.interfaceNumber;
        inEndpoint = builder.inEndpoint;
        outEndpoint = builder.outEndpoint;
        backend = Objects.requireNonNull(builder.backend);
        openTimeout = Objects.requireNonNull(builder.openTimeout);
        androidFd = builder.androidFd;
        zeroLengthInPolicy = Objects.requireNonNull(builder.zeroLengthInPolicy);
        ringCapacity = builder.ringCapacity;
        if (vid < 0 || vid > 65535) throw new IllegalArgumentException("vid");
        if (pid < 0 || pid > 65535) throw new IllegalArgumentException("pid");
        if (ringCapacity < 0) throw new IllegalArgumentException("ringCapacity");
    }

    private static Integer optionalByte(Integer value) {
        if (value != null && (value < 0 || value > 255)) throw new IllegalArgumentException("Expected USB byte value");
        return value;
    }

    public String deviceId() { return deviceId; }
    public Integer configurationValue() { return configurationValue; }
    public Integer alternateSetting() { return alternateSetting; }
    public Boolean detachKernelDriver() { return detachKernelDriver; }
    public Transport transport() { return Transport.USB; }
    public int vid() { return vid; }
    public int pid() { return pid; }
    public String serialNumber() { return serialNumber; }
    public int interfaceNumber() { return interfaceNumber; }
    public int inEndpoint() { return inEndpoint; }
    public int outEndpoint() { return outEndpoint; }
    public Backend backend() { return backend; }
    public Duration openTimeout() { return openTimeout; }
    public int androidFd() { return androidFd; }
    public ZeroLengthInPolicy zeroLengthInPolicy() { return zeroLengthInPolicy; }
    public int ringCapacity() { return ringCapacity; }

    public static Builder builder(int vid, int pid) { return new Builder(vid, pid); }

    public static final class Builder {
        private final int vid;
        private final int pid;
        private String deviceId;
        private Integer configurationValue, alternateSetting;
        private Boolean detachKernelDriver;
        private String serialNumber;
        private int interfaceNumber = -1;
        private int inEndpoint = -1;
        private int outEndpoint = -1;
        private Backend backend = Backend.AUTO;
        private Duration openTimeout = Duration.ZERO;
        private int androidFd = -1;
        private ZeroLengthInPolicy zeroLengthInPolicy = ZeroLengthInPolicy.IGNORE;
        private int ringCapacity;

        private Builder(int vid, int pid) {
            this.vid = vid;
            this.pid = pid;
        }

        public Builder endpointIn(int value) { return inEndpoint(value); }
        public Builder endpointOut(int value) { return outEndpoint(value); }
        public Builder deviceName(String value) { return deviceId(value); }
        public Builder deviceId(String value) { deviceId = value; return this; }
        public Builder configurationValue(Integer value) { configurationValue = value; return this; }
        public Builder alternateSetting(Integer value) { alternateSetting = value; return this; }
        public Builder detachKernelDriver(Boolean value) { detachKernelDriver = value; return this; }
        public Builder serialNumber(String value) { serialNumber = value; return this; }
        public Builder interfaceNumber(int value) { interfaceNumber = value; return this; }
        public Builder inEndpoint(int value) { inEndpoint = value; return this; }
        public Builder outEndpoint(int value) { outEndpoint = value; return this; }
        public Builder backend(Backend value) { backend = value; return this; }
        public Builder openTimeout(Duration value) { openTimeout = value; return this; }
        public Builder androidFd(int value) { androidFd = value; return this; }
        public Builder zeroLengthInPolicy(ZeroLengthInPolicy value) { zeroLengthInPolicy = value; return this; }
        public Builder ringCapacity(int value) { ringCapacity = value; return this; }
        public UsbEndpoint build() { return new UsbEndpoint(this); }
    }
}
