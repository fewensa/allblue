package io.allblue.core.endpoint;

import io.allblue.core.*;
import java.util.*;
import java.time.Duration;

public final class BleEndpoint implements Endpoint {
    private final String deviceId;
    private final BleProfile profile;
    private final String serviceUuid;
    private final String writeUuid;
    private final String notifyUuid;
    private final String flowUuid;
    private final int writeWithResponse;
    private final WriteMode writeMode;
    private final int overrideChunkSize;
    private final CustomFlowConfig customFlow;
    private final Duration connectTimeout;
    private final BleServiceSelectionOrder serviceSelectionOrder;
    private final Integer preferredMtu;
    private final Duration writeStallTimeout, interChunkDelay;
    private final boolean ivtFallbackOnCreditTimeout;
    private final List<BleProfileCandidate> profileCandidates;
    private final int ringCapacity;

    private BleEndpoint(Builder builder) {
        deviceId = Objects.requireNonNull(builder.deviceId);
        profile = Objects.requireNonNull(builder.profile);
        serviceUuid = builder.serviceUuid;
        writeUuid = builder.writeUuid;
        notifyUuid = builder.notifyUuid;
        flowUuid = builder.flowUuid;
        writeWithResponse = builder.writeWithResponse;
        writeMode = Objects.requireNonNull(builder.writeMode);
        overrideChunkSize = builder.overrideChunkSize;
        customFlow = builder.customFlow;
        connectTimeout = Objects.requireNonNull(builder.connectTimeout);
        serviceSelectionOrder = Objects.requireNonNull(builder.serviceSelectionOrder);
        preferredMtu = builder.preferredMtu;
        if (preferredMtu != null && (preferredMtu < 23 || preferredMtu > 517))
            throw new IllegalArgumentException("preferredMtu must be in 23..517");
        writeStallTimeout = validDuration(builder.writeStallTimeout);
        interChunkDelay = validDuration(builder.interChunkDelay);
        ivtFallbackOnCreditTimeout = builder.ivtFallbackOnCreditTimeout;
        List<BleProfileCandidate> candidates = new ArrayList<>(builder.profileCandidates);
        candidates.forEach(Objects::requireNonNull);
        profileCandidates = Collections.unmodifiableList(candidates);
        ringCapacity = builder.ringCapacity;
        if (writeWithResponse < -1 || writeWithResponse > 1) throw new IllegalArgumentException("writeWithResponse");
        if (overrideChunkSize < 0) throw new IllegalArgumentException("overrideChunkSize");
        if (ringCapacity < 0) throw new IllegalArgumentException("ringCapacity");
    }

    private static Duration validDuration(Duration value) {
        if (value.isNegative() || value.compareTo(Duration.ofMillis(0xffff_ffffL)) > 0 ||
                value.getNano() % 1_000_000 != 0) throw new IllegalArgumentException("Expected whole milliseconds");
        return value;
    }
    public Integer preferredMtu() { return preferredMtu; }
    public Duration writeStallTimeout() { return writeStallTimeout; }
    public Duration interChunkDelay() { return interChunkDelay; }
    public boolean ivtFallbackOnCreditTimeout() { return ivtFallbackOnCreditTimeout; }
    public List<BleProfileCandidate> profileCandidates() { return profileCandidates; }
    public Transport transport() { return Transport.BLE; }
    public String deviceId() { return deviceId; }
    public BleProfile profile() { return profile; }
    public String serviceUuid() { return serviceUuid; }
    public String writeUuid() { return writeUuid; }
    public String notifyUuid() { return notifyUuid; }
    public String flowUuid() { return flowUuid; }
    public int writeWithResponse() { return writeWithResponse; }
    public WriteMode writeMode() { return writeMode; }
    public int overrideChunkSize() { return overrideChunkSize; }
    public CustomFlowConfig customFlow() { return customFlow; }
    public Duration connectTimeout() { return connectTimeout; }
    public BleServiceSelectionOrder serviceSelectionOrder() { return serviceSelectionOrder; }
    public int ringCapacity() { return ringCapacity; }

    public static Builder builder(String deviceId) { return new Builder(deviceId); }

    public static final class Builder {
        private final String deviceId;
        private BleProfile profile = BleProfile.AUTO;
        private String serviceUuid;
        private String writeUuid;
        private String notifyUuid;
        private String flowUuid;
        private int writeWithResponse = -1;
        private WriteMode writeMode = WriteMode.DEFAULT;
        private int overrideChunkSize;
        private CustomFlowConfig customFlow;
        private Duration connectTimeout = Duration.ZERO;
        private BleServiceSelectionOrder serviceSelectionOrder = BleServiceSelectionOrder.AUTO;
        private Integer preferredMtu;
        private Duration writeStallTimeout = Duration.ZERO, interChunkDelay = Duration.ZERO;
        private boolean ivtFallbackOnCreditTimeout;
        private List<BleProfileCandidate> profileCandidates = Collections.emptyList();
        private int ringCapacity;

        private Builder(String deviceId) {
            this.deviceId = deviceId;
        }

        public Builder profile(BleProfile value) { profile = value; return this; }
        public Builder serviceUuid(String value) { serviceUuid = value; return this; }
        public Builder writeUuid(String value) { writeUuid = value; return this; }
        public Builder notifyUuid(String value) { notifyUuid = value; return this; }
        public Builder flowUuid(String value) { flowUuid = value; return this; }
        public Builder writeWithResponse(int value) { writeWithResponse = value; return this; }
        public Builder writeMode(WriteMode value) { writeMode = value; return this; }
        public Builder overrideChunkSize(int value) { overrideChunkSize = value; return this; }
        public Builder customFlow(CustomFlowConfig value) { customFlow = value; return this; }
        public Builder connectTimeout(Duration value) { connectTimeout = value; return this; }
        public Builder serviceSelectionOrder(BleServiceSelectionOrder value) { serviceSelectionOrder = value; return this; }
        public Builder preferredMtu(Integer value) { preferredMtu = value; return this; }
        public Builder writeStallTimeout(Duration value) { writeStallTimeout = value; return this; }
        public Builder ivtFallbackOnCreditTimeout(boolean value) { ivtFallbackOnCreditTimeout = value; return this; }
        public Builder interChunkDelay(Duration value) { interChunkDelay = value; return this; }
        public Builder profileCandidates(List<BleProfileCandidate> value) { profileCandidates = value; return this; }
        public Builder ringCapacity(int value) { ringCapacity = value; return this; }
        public Builder writeWithResponse(boolean value) { return writeWithResponse(value ? 1 : 0); }
        public BleEndpoint build() { return new BleEndpoint(this); }
    }
}
