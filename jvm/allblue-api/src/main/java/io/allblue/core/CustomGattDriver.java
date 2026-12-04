package io.allblue.core;

import java.time.Duration;

/** Optional GATT observations provided by an externally managed BLE connection. */
public interface CustomGattDriver extends CustomDriver {
    @Override default Transport transport() { return Transport.BLE; }
    byte[] readCharacteristic(String characteristicUuid, String serviceUuid, Duration timeout);
    BleProfileInfo profileInfo();
    /** sharedPeerLimit is the latest optional IVT payload limit observed by this channel. */
    BleMtu mtu(Integer sharedPeerLimit);
    default boolean observesMtu() { return false; }
}
