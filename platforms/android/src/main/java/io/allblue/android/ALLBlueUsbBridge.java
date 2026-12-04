package io.allblue.android;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbDeviceConnection;
import android.hardware.usb.UsbManager;
import android.os.Looper;
import java.util.ArrayList;
import java.util.List;
import java.util.HashMap;
import java.util.Map;
import java.util.UUID;
import java.util.concurrent.ConcurrentHashMap;
import java.util.concurrent.ArrayBlockingQueue;
import java.util.concurrent.TimeUnit;

/** Android USB Host discovery, permission and borrowed descriptor handoff. */
public final class ALLBlueUsbBridge {
    private static final String ACTION = "io.allblue.android.USB_PERMISSION.";
    static final int INVALID_ARG = -1, NOT_FOUND = -2, PERMISSION = -3, TIMEOUT = -4,
            UNSUPPORTED = -7, IO = -9;
    private static final ConcurrentHashMap<Integer, Runnable> connections =
            new ConcurrentHashMap<>();

    private ALLBlueUsbBridge() {}

    public static final class DeviceInfo {
        public final String deviceName, productName;
        public final int vendorId, productId, interfaceCount;
        public final boolean hasPermission;

        DeviceInfo(UsbDevice device, boolean permitted) {
            deviceName = device.getDeviceName();
            vendorId = device.getVendorId();
            productId = device.getProductId();
            interfaceCount = device.getInterfaceCount();
            hasPermission = permitted;
            String name = null;
            if (permitted) {
                try {
                    name = device.getProductName();
                } catch (SecurityException ignored) {
                    // Permission may have been revoked since enumeration.
                }
            }
            productName = name;
        }
    }

    public static List<DeviceInfo> devices() {
        List<DeviceInfo> devices = new ArrayList<>();
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager != null) {
            for (UsbDevice device : manager.getDeviceList().values()) {
                devices.add(new DeviceInfo(device, manager.hasPermission(device)));
            }
        }
        return devices;
    }

    // A device name can be reused after unplug. Only the opaque token is handed
    // to callers; resolve it against the current UsbManager snapshot at use.
    private static Context trackedContext;
    private static final Map<String, String> attachmentIds = new HashMap<>();
    private static final BroadcastReceiver attachments = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            UsbDevice device = intent.getParcelableExtra(UsbManager.EXTRA_DEVICE);
            if (device == null) return;
            synchronized (ALLBlueUsbBridge.class) {
                if (context.getApplicationContext() != trackedContext) return;
                if (UsbManager.ACTION_USB_DEVICE_DETACHED.equals(intent.getAction())) {
                    attachmentIds.remove(device.getDeviceName());
                }
            }
            changed();
        }
    };

    private static boolean nativeWatching;
    static synchronized void enableNativeEvents() { nativeWatching = true; }
    private static native void devicesChanged();
    private static void changed() {
        boolean notify;
        synchronized (ALLBlueUsbBridge.class) { notify = nativeWatching; }
        if (notify) devicesChanged();
    }

    private static synchronized Map<String, UsbDevice> current(UsbManager manager) {
        Context context = ALLBlueAndroidHost.requireContext();
        if (trackedContext != context) {
            if (trackedContext != null) trackedContext.unregisterReceiver(attachments);
            attachmentIds.clear();
            IntentFilter filter = new IntentFilter(UsbManager.ACTION_USB_DEVICE_ATTACHED);
            filter.addAction(UsbManager.ACTION_USB_DEVICE_DETACHED);
            ALLBlueAndroidHost.registerUnexportedReceiver(attachments, filter);
            trackedContext = context;
        }
        Map<String, UsbDevice> devices = manager.getDeviceList();
        attachmentIds.keySet().retainAll(devices.keySet());
        for (String name : devices.keySet()) {
            if (!attachmentIds.containsKey(name)) attachmentIds.put(name, UUID.randomUUID().toString());
        }
        return devices;
    }

    // Fixed-width fields, no textual delimiter (names and serials are opaque).
    static synchronized String[] snapshot() {
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return new String[] { Integer.toString(UNSUPPORTED) };
        List<String> rows = new ArrayList<>();
        rows.add("0");
        for (UsbDevice device : current(manager).values()) {
            boolean granted = manager.hasPermission(device);
            DeviceInfo info = new DeviceInfo(device, granted);
            String serial = null;
            if (granted) {
                try { serial = device.getSerialNumber(); }
                catch (SecurityException ignored) { /* detached or revoked */ }
            }
            rows.add(attachmentIds.get(info.deviceName));
            rows.add(Integer.toString(info.vendorId));
            rows.add(Integer.toString(info.productId));
            rows.add(info.productName == null ? info.deviceName : info.productName);
            rows.add(serial == null ? "" : serial);
        }
        return rows.toArray(new String[0]);
    }

    private static synchronized UsbDevice selected(UsbManager manager, String id) {
        for (UsbDevice device : current(manager).values()) {
            if (id.equals(attachmentIds.get(device.getDeviceName()))) return device;
        }
        return null;
    }

    static int access(String id, boolean interactive, long timeoutMillis) {
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return UNSUPPORTED;
        UsbDevice device = selected(manager, id);
        if (device == null) return NOT_FOUND;
        if (manager.hasPermission(device)) return 0;
        if (!interactive) return PERMISSION;
        int status = requestPermission(device, timeoutMillis);
        device = selected(manager, id);
        if (device == null) return NOT_FOUND;
        if (status != 0) return status;
        if (!manager.hasPermission(device)) return PERMISSION;
        changed();
        return 0;
    }

    static synchronized int openSelected(String id) {
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return UNSUPPORTED;
        UsbDevice device = selected(manager, id);
        if (device == null) return NOT_FOUND;
        int fd = openDeviceFd(device);
        if (fd >= 0 && selected(manager, id) == null) {
            closeConnection(fd);
            return NOT_FOUND;
        }
        return fd;
    }

    static int pendingIntentFlags() {
        return ALLBlueAndroidHost.mutablePendingIntentFlags(PendingIntent.FLAG_UPDATE_CURRENT);
    }

    static Intent permissionIntent(String action) {
        return ALLBlueAndroidHost.createExplicitPackageIntent(action);
    }

    static int awaitPermission(String action, long timeoutMillis, Runnable request)
            throws InterruptedException {
        return awaitPermission(action, null, timeoutMillis, request);
    }

    private static int awaitPermission(String action, UsbDevice selected, long timeoutMillis,
            Runnable request) throws InterruptedException {
        Context context = ALLBlueAndroidHost.requireContext();
        ArrayBlockingQueue<Integer> replies = new ArrayBlockingQueue<>(1);
        BroadcastReceiver receiver = new BroadcastReceiver() {
            @Override
            public void onReceive(Context ignored, Intent intent) {
                if (selected != null && !selected.equals(intent.getParcelableExtra(UsbManager.EXTRA_DEVICE))) return;
                if (UsbManager.ACTION_USB_DEVICE_DETACHED.equals(intent.getAction())) {
                    replies.offer(NOT_FOUND);
                } else if (action.equals(intent.getAction())) {
                    replies.offer(intent.getBooleanExtra(UsbManager.EXTRA_PERMISSION_GRANTED, false) ? 0 : PERMISSION);
                }
            }
        };
        IntentFilter filter = new IntentFilter(action);
        if (selected != null) filter.addAction(UsbManager.ACTION_USB_DEVICE_DETACHED);
        ALLBlueAndroidHost.registerUnexportedReceiver(receiver, filter);
        try {
            request.run();
            Integer status = replies.poll(timeoutMillis, TimeUnit.MILLISECONDS);
            return status == null ? TIMEOUT : status;
        } finally {
            context.unregisterReceiver(receiver);
        }
    }

    /** Call on a worker thread. Returns zero on success or a negative error code. */
    public static int requestPermission(UsbDevice device, long timeoutMillis) {
        if (device == null || timeoutMillis < 0) return INVALID_ARG;
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return UNSUPPORTED;
        try {
            if (manager.hasPermission(device)) return 0;
            if (Looper.myLooper() == Looper.getMainLooper()) return INVALID_ARG;
            Context context = ALLBlueAndroidHost.requireContext();
            String action = ACTION + UUID.randomUUID();
            PendingIntent pending = PendingIntent.getBroadcast(
                    context, 0, permissionIntent(action), pendingIntentFlags());
            try {
                return awaitPermission(action, device, timeoutMillis,
                        () -> manager.requestPermission(device, pending));
            } finally {
                pending.cancel();
            }
        } catch (SecurityException denied) {
            return PERMISSION;
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            return IO;
        }
    }

    /** Returns a borrowed descriptor. Keep the connection until native open has returned. */
    public static int openDeviceFd(UsbDevice device) {
        if (device == null) return INVALID_ARG;
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return UNSUPPORTED;
        try {
            if (!manager.hasPermission(device)) return PERMISSION;
            UsbDeviceConnection connection = manager.openDevice(device);
            if (connection == null) return NOT_FOUND;
            return retain(connection.getFileDescriptor(), connection::close);
        } catch (SecurityException denied) {
            return PERMISSION;
        }
    }

    static int retain(int fd, Runnable close) {
        if (fd < 0 || connections.putIfAbsent(fd, close) != null) {
            close.run();
            return IO;
        }
        return fd;
    }

    public static int requestAndOpenDevice(Context context, UsbDevice device, long timeoutMillis) {
        ALLBlueAndroidHost.initialize(context);
        int status = requestPermission(device, timeoutMillis);
        return status == 0 ? openDeviceFd(device) : status;
    }

    public static void closeConnection(int fd) {
        Runnable close = connections.remove(fd);
        if (close != null) close.run();
    }
}
