package io.allblue.android;

import android.bluetooth.BluetoothDevice;
import android.bluetooth.le.ScanRecord;
import android.bluetooth.le.ScanResult;
import android.os.ParcelUuid;
import android.util.SparseArray;
import java.util.ArrayList;
import java.util.Arrays;
import java.util.Collections;
import java.util.HashSet;
import java.util.List;
import java.util.Map;
import java.util.Set;

/** Copies Android scan fields into one advertisement for the native callback. */
final class BleScanAdvertisement {
    private BleScanAdvertisement() {}

    static void forward(ALLBlueBleBridge.NativeCallbacks nativeCallbacks, long nativeScanHandle, ScanResult result) {
        BluetoothDevice device = result.getDevice();
        if (device == null || device.getAddress() == null) {
            return;
        }
        ScanRecord record = result.getScanRecord();
        String localName = record != null ? DeviceText.sanitize(record.getDeviceName()) : null;
        String name = ALLBlueBleBridge.safeDeviceName(device);
        if (name == null) name = localName;
        int rssi = result.getRssi();
        boolean connectable =
                ALLBlueAndroidHost.currentSdkInt() >= android.os.Build.VERSION_CODES.O
                        ? result.isConnectable()
                        : true;

        String[] serviceUuids = extractServiceUuids(record);
        ManufacturerFrames frames = new ManufacturerFrames(record == null ? null : record.getBytes(),
                record == null ? null : record.getManufacturerSpecificData());
        Map<ParcelUuid, byte[]> serviceData = record == null ? Collections.emptyMap() : record.getServiceData();
        if (serviceData == null) serviceData = Collections.emptyMap();
        String[] keys = new String[serviceData.size()];
        byte[][] values = new byte[keys.length][];
        int i = 0;
        for (Map.Entry<ParcelUuid, byte[]> entry : serviceData.entrySet()) {
            keys[i] = entry.getKey().toString();
            values[i++] = entry.getValue().clone();
        }
        nativeCallbacks.onScanResult(
                nativeScanHandle,
                device.getAddress(),
                name != null ? name : "",
                rssi,
                connectable,
                serviceUuids,
                frames.companyIds(),
                frames.data.toArray(new byte[0][]),
                localName,
                record == null ? Integer.MIN_VALUE : record.getTxPowerLevel(),
                keys,
                values);
    }

    static final class ManufacturerFrames {
        final List<Integer> ids = new ArrayList<>();
        final List<byte[]> data = new ArrayList<>();

        ManufacturerFrames(byte[] raw, SparseArray<byte[]> grouped) {
            Set<Integer> observed = new HashSet<>();
            for (int i = 0; raw != null && i < raw.length;) {
                int length = raw[i++] & 0xff;
                if (length == 0 || length > raw.length - i) break;
                if (length >= 3 && (raw[i] & 0xff) == 0xff) {
                    int company = (raw[i + 1] & 0xff) | ((raw[i + 2] & 0xff) << 8);
                    ids.add(company);
                    observed.add(company);
                    data.add(Arrays.copyOfRange(raw, i + 3, i + length));
                }
                i += length;
            }
            for (int i = 0; grouped != null && i < grouped.size(); i++) {
                int company = grouped.keyAt(i);
                if (observed.contains(company)) continue;
                ids.add(company);
                byte[] payload = grouped.valueAt(i);
                data.add(payload == null ? new byte[0] : payload.clone());
            }
        }

        int[] companyIds() {
            int[] result = new int[ids.size()];
            for (int i = 0; i < result.length; i++) result[i] = ids.get(i);
            return result;
        }
    }

    private static String[] extractServiceUuids(ScanRecord record) {
        if (record == null) {
            return new String[0];
        }
        List<ParcelUuid> uuids = record.getServiceUuids();
        if (uuids == null || uuids.isEmpty()) {
            return new String[0];
        }
        List<String> out = new ArrayList<>(uuids.size());
        for (ParcelUuid parcel : uuids) {
            if (parcel != null && parcel.getUuid() != null) {
                out.add(parcel.getUuid().toString());
            }
        }
        return out.toArray(new String[0]);
    }
}
