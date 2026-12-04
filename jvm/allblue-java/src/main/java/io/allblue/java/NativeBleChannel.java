package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.BleEndpoint;
import io.allblue.jni.BleNative;
import java.time.Duration;
import java.util.Objects;
import java.util.function.Consumer;

final class NativeBleChannel extends NativeChannel implements BleChannel {
    NativeBleChannel(long token) { super(token); }

    static long endpointOperation(BleEndpoint e, long control, boolean interactive, int operation) {
        byte[][] text = {Net.utf8(e.deviceId()), Net.utf8(e.serviceUuid()), Net.utf8(e.writeUuid()),
                Net.utf8(e.notifyUuid()), Net.utf8(e.flowUuid())};
        int[] options = {e.profile().code(), e.writeWithResponse(), e.writeMode().code(), e.overrideChunkSize(),
                e.serviceSelectionOrder().ordinal(), e.preferredMtu() == null ? 0 : e.preferredMtu(),
                e.ivtFallbackOnCreditTimeout() ? 1 : 0, (int)Desktop.millis(e.connectTimeout()), e.ringCapacity(),
                (int)e.writeStallTimeout().toMillis(), (int)e.interChunkDelay().toMillis()};
        byte[][] values = new byte[Math.multiplyExact(4, e.profileCandidates().size())][];
        int[] kinds = new int[values.length];
        int i = 0;
        for (BleProfileCandidate candidate : e.profileCandidates()) {
            for (BleUuidMatch match : new BleUuidMatch[]{candidate.service(), candidate.write(),
                    candidate.notification(), candidate.flow()}) {
                if (match != null) {
                    values[i] = Net.utf8(match.value());
                    kinds[i] = match.kind().ordinal();
                }
                i++;
            }
        }
        CustomFlowConfig flow = e.customFlow();
        return BleNative.endpointOperation(text, options, Desktop.parser(flow), flow == null ? 0 : flow.initialCredits(),
                flow == null ? 0 : flow.initialMtu(), values, kinds, control, interactive, operation);
    }

    @Override public byte[] readCharacteristic(String characteristic, String service, Duration timeout) {
        Objects.requireNonNull(characteristic);
        return handle.use(h -> BleNative.readCharacteristic(h, Net.utf8(service), Net.utf8(characteristic),
                Desktop.millis(timeout)));
    }

    private static Integer optional(int value) { return value == 0 ? null : value; }
    private static BleMtu limits(int[] v) { return new BleMtu(optional(v[0]), optional(v[1]), optional(v[2]), v[3]); }
    @Override public BleMtu mtu() { return handle.use(h -> limits(BleNative.mtu(h))); }

    @Override public WatchSubscription watchMtu(Consumer<BleMtu> listener, Consumer<Throwable> onError) {
        return BleObservation.start(() -> handle.use(BleNative::watchMtu),
                observer -> limits(BleNative.nextMtu(observer)), listener, onError);
    }

    @Override public BleProfileInfo profileInfo() {
        return handle.use(h -> {
            int[] options = new int[2];
            String[] ids = BleNative.profile(h, options);
            for (WriteMode mode : WriteMode.values()) {
                if (mode.code() == options[1])
                    return new BleProfileInfo(ids[0], ids[1], ids[2], ids[3], options[0] != 0, mode);
            }
            throw new IllegalStateException("Unknown native write mode " + options[1]);
        });
    }
}
