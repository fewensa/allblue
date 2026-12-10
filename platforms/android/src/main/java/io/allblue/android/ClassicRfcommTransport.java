package io.allblue.android;

import android.bluetooth.BluetoothAdapter;
import android.bluetooth.BluetoothDevice;
import android.bluetooth.BluetoothSocket;
import android.os.ParcelUuid;
import java.io.IOException;
import java.io.InputStream;
import java.io.OutputStream;
import java.util.ArrayList;
import java.util.List;
import java.util.Set;
import java.util.UUID;

/**
 * Package-private transport seam around Android {@link BluetoothAdapter} and
 * {@link BluetoothSocket} so Classic discovery and RFCOMM logic can be unit tested on JVM.
 */
final class ClassicRfcommTransport {

    private ClassicRfcommTransport() {}

    interface AdapterProvider {
        AdapterHandle getAdapter();
    }

    interface AdapterHandle {
        boolean isEnabled();

        List<DeviceRecord> getBondedDevices();

        boolean startDiscovery();

        void cancelDiscovery();

        RemoteDeviceHandle getRemoteDevice(String address);
    }

    interface RemoteDeviceHandle {
        SocketHandle createRfcommSocketToServiceRecord(UUID uuid) throws IOException;

        SocketHandle createInsecureRfcommSocketToServiceRecord(UUID uuid) throws IOException;
    }

    interface SocketHandle {
        void connect() throws IOException;

        InputStream getInputStream() throws IOException;

        OutputStream getOutputStream() throws IOException;

        void close() throws IOException;
    }

    static final class DeviceRecord {
        final String address;
        final String name;
        final int deviceType;
        final String[] uuids;

        DeviceRecord(String address, String name, int deviceType, String[] uuids) {
            this.address = address;
            this.name = DeviceText.sanitize(name);
            this.deviceType = deviceType;
            this.uuids = uuids != null ? uuids : new String[0];
        }
    }

    static AdapterProvider defaultProvider() {
        return new AndroidAdapterProvider();
    }

    static String safeDeviceName(BluetoothDevice device) {
        try {
            return DeviceText.sanitize(device.getName());
        } catch (SecurityException ignored) {
            return null;
        }
    }

    static int safeDeviceType(BluetoothDevice device) {
        try {
            return device.getType();
        } catch (SecurityException ignored) {
            return BluetoothDevice.DEVICE_TYPE_UNKNOWN;
        }
    }

    static int safeBondState(BluetoothDevice device) {
        try {
            return device.getBondState();
        } catch (SecurityException ignored) {
            return BluetoothDevice.BOND_NONE;
        }
    }

    static String[] safeDeviceUuids(BluetoothDevice device) {
        try {
            ParcelUuid[] parcels = device.getUuids();
            if (parcels == null || parcels.length == 0) {
                return new String[0];
            }
            List<String> out = new ArrayList<>(parcels.length);
            for (ParcelUuid parcel : parcels) {
                if (parcel != null && parcel.getUuid() != null) {
                    out.add(parcel.getUuid().toString());
                }
            }
            return out.toArray(new String[0]);
        } catch (SecurityException ignored) {
            return new String[0];
        }
    }

    private static final class AndroidAdapterProvider implements AdapterProvider {
        @Override
        public AdapterHandle getAdapter() {
            BluetoothAdapter adapter = ALLBlueAndroidHost.getBluetoothAdapter();
            return adapter != null ? new AndroidAdapterHandle(adapter) : null;
        }
    }

    private static final class AndroidAdapterHandle implements AdapterHandle {
        private final BluetoothAdapter adapter;

        AndroidAdapterHandle(BluetoothAdapter adapter) {
            this.adapter = adapter;
        }

        @Override
        public boolean isEnabled() {
            return adapter.isEnabled();
        }

        @Override
        public List<DeviceRecord> getBondedDevices() {
            Set<BluetoothDevice> bonded = adapter.getBondedDevices();
            if (bonded == null || bonded.isEmpty()) {
                return new ArrayList<>();
            }
            List<DeviceRecord> out = new ArrayList<>(bonded.size());
            for (BluetoothDevice device : bonded) {
                if (device == null || device.getAddress() == null) {
                    continue;
                }
                out.add(
                        new DeviceRecord(
                                device.getAddress(),
                                safeDeviceName(device),
                                safeDeviceType(device),
                                safeDeviceUuids(device)));
            }
            return out;
        }

        @Override
        public boolean startDiscovery() {
            return adapter.startDiscovery();
        }

        @Override
        public void cancelDiscovery() {
            adapter.cancelDiscovery();
        }

        @Override
        public RemoteDeviceHandle getRemoteDevice(String address) {
            BluetoothDevice device = adapter.getRemoteDevice(address);
            return new RemoteDeviceHandle() {
                @Override
                public SocketHandle createRfcommSocketToServiceRecord(UUID uuid)
                        throws IOException {
                    return new AndroidSocketHandle(device.createRfcommSocketToServiceRecord(uuid));
                }

                @Override
                public SocketHandle createInsecureRfcommSocketToServiceRecord(UUID uuid)
                        throws IOException {
                    return new AndroidSocketHandle(
                            device.createInsecureRfcommSocketToServiceRecord(uuid));
                }
            };
        }
    }

    private static final class AndroidSocketHandle implements SocketHandle {
        private final BluetoothSocket socket;

        AndroidSocketHandle(BluetoothSocket socket) {
            this.socket = socket;
        }

        @Override
        public void connect() throws IOException {
            socket.connect();
        }

        @Override
        public InputStream getInputStream() throws IOException {
            return socket.getInputStream();
        }

        @Override
        public OutputStream getOutputStream() throws IOException {
            return socket.getOutputStream();
        }

        @Override
        public void close() throws IOException {
            socket.close();
        }
    }
}
