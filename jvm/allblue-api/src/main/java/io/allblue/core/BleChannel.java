package io.allblue.core;

import java.time.Duration;
import java.util.function.Consumer;

public interface BleChannel extends ALLBlueChannel {
    byte[] readCharacteristic(String characteristicUuid, String serviceUuid, Duration timeout);
    default byte[] readCharacteristic(String characteristicUuid) {
        return readCharacteristic(characteristicUuid, null, Duration.ofSeconds(2));
    }
    BleMtu mtu();
    WatchSubscription watchMtu(Consumer<BleMtu> listener, Consumer<Throwable> onError);
    default WatchSubscription watchMtu(Consumer<BleMtu> listener) {
        return watchMtu(listener, error -> { throw new RuntimeException(error); });
    }
    BleProfileInfo profileInfo();
}
