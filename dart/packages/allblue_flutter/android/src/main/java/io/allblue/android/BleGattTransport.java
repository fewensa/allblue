package io.allblue.android;

import android.bluetooth.BluetoothGatt;
import android.bluetooth.BluetoothGattCallback;
import android.bluetooth.BluetoothGattCharacteristic;
import android.bluetooth.BluetoothGattDescriptor;
import android.bluetooth.BluetoothGattService;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;
import java.util.UUID;

/**
 * Package-private transport seam around {@link BluetoothGatt} so the single-in-flight
 * GATT queue can be unit tested deterministically on a standard JVM.
 */
interface BleGattTransport {

    final class CharacteristicSnapshot {
        final String uuid;
        final int properties;

        CharacteristicSnapshot(String uuid, int properties) {
            this.uuid = uuid;
            this.properties = properties;
        }
    }

    final class ServiceSnapshot {
        final String uuid;
        final List<CharacteristicSnapshot> characteristics;

        ServiceSnapshot(String uuid, List<CharacteristicSnapshot> characteristics) {
            this.uuid = uuid;
            this.characteristics = characteristics;
        }
    }

    interface SessionCallbacks {
        void onConnected(
                long connHandle,
                int mtu,
                String[] serviceUuids,
                int[] serviceCharCounts,
                String[] charUuids,
                int[] charProperties);

        void onConnectFailed(long connHandle, int errorCode, String message);

        void onDisconnected(long connHandle, int status);

        void onMtuChanged(long connHandle, int mtu);

        void onSubscribeComplete(long connHandle, String serviceUuid, String charUuid, int status);

        void onNotification(long connHandle, String serviceUuid, String charUuid, byte[] value);

        void onWriteComplete(long connHandle, int status);

        void onWriteReady(long connHandle);

        default void onRead(long handle, byte[] value, int status) {}

        void onRssiRead(long connHandle, int rssi, int status);
    }

    boolean requestMtu(int mtu);

    boolean discoverServices();

    List<ServiceSnapshot> getDiscoveredServices();

    int enableCccd(String serviceUuid, String charUuid, byte[] cccdValue, int sdkInt);

    int writeCharacteristic(
            String serviceUuid, String charUuid, int writeType, byte[] payload, int sdkInt);

    default boolean readCharacteristic(String service, String characteristic) { return false; }

    boolean readRemoteRssi();

    void disconnect();

    void close();

    static BluetoothGattCallback createAndroidCallback(BleGattSession session) {
        return new BluetoothGattCallback() {
            @Override
            public void onConnectionStateChange(BluetoothGatt gatt, int status, int newState) {
                if (session.isClosed()) {
                    if (gatt != null) {
                        BleGattSession.safeDisconnectAndClose(new AndroidGattTransport(gatt));
                    }
                    return;
                }
                if (gatt != null) {
                    session.attachTransportIfAbsent(new AndroidGattTransport(gatt));
                }
                session.handleConnectionStateChange(status, newState);
            }

            @Override
            public void onMtuChanged(BluetoothGatt gatt, int mtu, int status) {
                session.handleMtuChanged(mtu, status);
            }

            @Override
            public void onServicesDiscovered(BluetoothGatt gatt, int status) {
                session.handleServicesDiscovered(status);
            }

            @Override
            public void onDescriptorWrite(
                    BluetoothGatt gatt, BluetoothGattDescriptor descriptor, int status) {
                session.handleDescriptorWrite(status);
            }

            @Override
            public void onCharacteristicWrite(
                    BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, int status) {
                session.handleCharacteristicWrite(status);
            }

            @Override
            public void onCharacteristicChanged(
                    BluetoothGatt gatt, BluetoothGattCharacteristic characteristic, byte[] value) {
                if (ALLBlueAndroidHost.currentSdkInt() >= ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) {
                    dispatchAndroidNotification(session, characteristic, value);
                }
            }

            @Override
            @SuppressWarnings("deprecation")
            public void onCharacteristicChanged(
                    BluetoothGatt gatt, BluetoothGattCharacteristic characteristic) {
                if (ALLBlueAndroidHost.currentSdkInt() < ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) {
                    dispatchAndroidNotification(
                            session,
                            characteristic,
                            characteristic != null ? characteristic.getValue() : null);
                }
            }

            @Override
            public void onCharacteristicRead(BluetoothGatt gatt, BluetoothGattCharacteristic chr, byte[] value, int status) {
                if (ALLBlueAndroidHost.currentSdkInt() >= ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) session.handleRead(value, status);
            }

            @Override
            @SuppressWarnings("deprecation")
            public void onCharacteristicRead(BluetoothGatt gatt, BluetoothGattCharacteristic chr, int status) {
                if (ALLBlueAndroidHost.currentSdkInt() < ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) session.handleRead(chr.getValue(), status);
            }

            @Override
            public void onReadRemoteRssi(BluetoothGatt gatt, int rssi, int status) {
                session.handleReadRemoteRssi(rssi, status);
            }
        };
    }

    static void dispatchAndroidNotification(
            BleGattSession session, BluetoothGattCharacteristic characteristic, byte[] value) {
        if (characteristic == null || characteristic.getUuid() == null) {
            return;
        }
        BluetoothGattService service = characteristic.getService();
        if (service == null || service.getUuid() == null) {
            return;
        }
        session.handleNotification(
                service.getUuid().toString(), characteristic.getUuid().toString(), value);
    }

    final class AndroidGattTransport implements BleGattTransport {
        private final BluetoothGatt gatt;

        AndroidGattTransport(BluetoothGatt gatt) {
            this.gatt = gatt;
        }

        @Override
        public boolean requestMtu(int mtu) {
            return gatt.requestMtu(mtu);
        }

        @Override
        public boolean discoverServices() {
            return gatt.discoverServices();
        }

        @Override
        public List<ServiceSnapshot> getDiscoveredServices() {
            List<BluetoothGattService> services = gatt.getServices();
            if (services == null || services.isEmpty()) {
                return Collections.emptyList();
            }
            List<ServiceSnapshot> snapshots = new ArrayList<>(services.size());
            for (BluetoothGattService service : services) {
                if (service == null || service.getUuid() == null) {
                    continue;
                }
                List<BluetoothGattCharacteristic> chars = service.getCharacteristics();
                List<CharacteristicSnapshot> charSnapshots =
                        chars == null ? Collections.emptyList() : new ArrayList<>(chars.size());
                if (chars != null) {
                    for (BluetoothGattCharacteristic chr : chars) {
                        if (chr != null && chr.getUuid() != null) {
                            charSnapshots.add(
                                    new CharacteristicSnapshot(
                                            chr.getUuid().toString(), chr.getProperties()));
                        }
                    }
                }
                snapshots.add(new ServiceSnapshot(service.getUuid().toString(), charSnapshots));
            }
            return snapshots;
        }

        @Override
        public int enableCccd(String serviceUuid, String charUuid, byte[] cccdValue, int sdkInt) {
            BluetoothGattCharacteristic chr = findCharacteristic(serviceUuid, charUuid);
            if (chr == null) {
                return ALLBlueBleBridge.ERR_NOT_FOUND;
            }
            if (!gatt.setCharacteristicNotification(chr, true)) {
                return ALLBlueBleBridge.ERR_IO;
            }
            BluetoothGattDescriptor cccd = chr.getDescriptor(BleGattSession.CCCD_UUID);
            if (cccd == null) {
                return ALLBlueBleBridge.ERR_NOT_FOUND;
            }
            if (sdkInt >= ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) {
                return gatt.writeDescriptor(cccd, cccdValue);
            }
            return writeDescriptorLegacy(cccd, cccdValue);
        }

        @SuppressWarnings("deprecation")
        private int writeDescriptorLegacy(BluetoothGattDescriptor cccd, byte[] cccdValue) {
            cccd.setValue(cccdValue);
            return gatt.writeDescriptor(cccd)
                    ? BleGattSession.STATUS_SUCCESS
                    : ALLBlueBleBridge.ERR_IO;
        }

        @Override
        public int writeCharacteristic(
                String serviceUuid, String charUuid, int writeType, byte[] payload, int sdkInt) {
            BluetoothGattCharacteristic chr = findCharacteristic(serviceUuid, charUuid);
            if (chr == null) {
                return ALLBlueBleBridge.ERR_NOT_FOUND;
            }
            if (sdkInt >= ALLBlueAndroidHost.API_ANDROID_13_TIRAMISU) {
                return gatt.writeCharacteristic(chr, payload, writeType);
            }
            return writeCharacteristicLegacy(chr, writeType, payload);
        }

        @SuppressWarnings("deprecation")
        private int writeCharacteristicLegacy(
                BluetoothGattCharacteristic chr, int writeType, byte[] payload) {
            chr.setWriteType(writeType);
            chr.setValue(payload);
            return gatt.writeCharacteristic(chr)
                    ? BleGattSession.STATUS_SUCCESS
                    : ALLBlueBleBridge.ERR_IO;
        }

        @Override
        public boolean readCharacteristic(String service, String characteristic) {
            BluetoothGattCharacteristic chr = findCharacteristic(service, characteristic);
            return chr != null && gatt.readCharacteristic(chr);
        }

        @Override
        public boolean readRemoteRssi() {
            return gatt.readRemoteRssi();
        }

        @Override
        public void disconnect() {
            gatt.disconnect();
        }

        @Override
        public void close() {
            gatt.close();
        }

        private BluetoothGattCharacteristic findCharacteristic(
                String serviceUuid, String charUuid) {
            BluetoothGattService service = gatt.getService(UUID.fromString(serviceUuid));
            return service != null ? service.getCharacteristic(UUID.fromString(charUuid)) : null;
        }
    }
}
