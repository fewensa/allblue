package io.allblue.core.endpoint;

import io.allblue.core.*;
import java.util.Objects;

public final class SerialEndpoint implements Endpoint {
    public enum Parity { NONE, ODD, EVEN }
    public enum StopBits { ONE, TWO }
    public enum FlowControl { NONE, RTS_CTS, XON_XOFF }
    private final String path;
    private final int baudRate;
    private final int dataBits;
    private final Parity parity;
    private final StopBits stopBits;
    private final FlowControl flowControl;
    private final int vid;
    private final int pid;
    private final int androidFd;
    private final int ringCapacity;

    private SerialEndpoint(Builder builder) {
        path = Objects.requireNonNull(builder.path);
        baudRate = builder.baudRate;
        dataBits = builder.dataBits;
        parity = Objects.requireNonNull(builder.parity);
        stopBits = Objects.requireNonNull(builder.stopBits);
        flowControl = Objects.requireNonNull(builder.flowControl);
        vid = builder.vid;
        pid = builder.pid;
        androidFd = builder.androidFd;
        ringCapacity = builder.ringCapacity;
        if (baudRate <= 0) throw new IllegalArgumentException("baudRate");
        if (dataBits < 5 || dataBits > 8) throw new IllegalArgumentException("dataBits");
        if (vid < 0 || vid > 65535) throw new IllegalArgumentException("vid");
        if (pid < 0 || pid > 65535) throw new IllegalArgumentException("pid");
        if (ringCapacity < 0) throw new IllegalArgumentException("ringCapacity");
    }

    public Transport transport() { return Transport.SERIAL; }
    public String path() { return path; }
    public int baudRate() { return baudRate; }
    public int dataBits() { return dataBits; }
    public Parity parity() { return parity; }
    public StopBits stopBits() { return stopBits; }
    public FlowControl flowControl() { return flowControl; }
    public int vid() { return vid; }
    public int pid() { return pid; }
    public int androidFd() { return androidFd; }
    public int ringCapacity() { return ringCapacity; }

    public static Builder builder(String path) { return new Builder(path); }

    public static final class Builder {
        private String path;
        private int baudRate = 115200;
        private int dataBits = 8;
        private Parity parity = Parity.NONE;
        private StopBits stopBits = StopBits.ONE;
        private FlowControl flowControl = FlowControl.NONE;
        private int vid;
        private int pid;
        private int androidFd = -1;
        private int ringCapacity;

        private Builder(String path) {
            this.path = path;
        }

        public Builder deviceName(String value) { path = value; return this; }
        public Builder baudRate(int value) { baudRate = value; return this; }
        public Builder dataBits(int value) { dataBits = value; return this; }
        public Builder parity(Parity value) { parity = value; return this; }
        public Builder stopBits(StopBits value) { stopBits = value; return this; }
        public Builder flowControl(FlowControl value) { flowControl = value; return this; }
        public Builder vid(int value) { vid = value; return this; }
        public Builder pid(int value) { pid = value; return this; }
        public Builder androidFd(int value) { androidFd = value; return this; }
        public Builder ringCapacity(int value) { ringCapacity = value; return this; }
        public SerialEndpoint build() { return new SerialEndpoint(this); }
    }
}
