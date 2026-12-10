package io.allblue.android;

import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.hardware.usb.UsbDevice;
import android.hardware.usb.UsbDeviceConnection;
import android.hardware.usb.UsbManager;
import android.hardware.usb.UsbInterface;
import android.os.Looper;
import java.util.ArrayList;
import java.util.Arrays;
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
            UNSUPPORTED = -7, IO = -9, CANCELLED = -11;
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
            productName = DeviceText.sanitize(name);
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
    static final int ATTACHED = 1, GRANTED = 2, DETACHED = 3;
    private static Context trackedContext;
    private static final Map<String, Attachment> attached = new HashMap<>();

    private static final class Attachment {
        final String id = UUID.randomUUID().toString();
        String[] row;
        boolean granted;
    }

    private static final BroadcastReceiver attachments = new BroadcastReceiver() {
        @Override public void onReceive(Context context, Intent intent) {
            UsbDevice device = intent.getParcelableExtra(UsbManager.EXTRA_DEVICE);
            if (device == null) return;
            synchronized (ALLBlueUsbBridge.class) {
                if (context.getApplicationContext() != trackedContext) return;
                if (UsbManager.ACTION_USB_DEVICE_DETACHED.equals(intent.getAction())) {
                    remove(device.getDeviceName());
                } else {
                    current(ALLBlueAndroidHost.getUsbManager());
                }
            }
        }
    };

    private static boolean nativeWatching;
    static synchronized void enableNativeEvents() { nativeWatching = true; }
    private static native void devicesChanged(int kind, String[] row);

    private static void remove(String name) {
        Attachment gone = attached.remove(name);
        if (gone != null && nativeWatching) devicesChanged(DETACHED, gone.row);
    }

    private static String[] describe(UsbDevice device, String id, boolean permitted) {
        DeviceInfo info = new DeviceInfo(device, permitted);
        String serial = null;
        if (permitted) {
            try { serial = device.getSerialNumber(); }
            catch (SecurityException ignored) { /* detached or revoked */ }
        }
        // The native backend receives the exact serial for selection. It cleans
        // descriptor text when publishing discovery records.
        StringBuilder interfaces = new StringBuilder();
        for (int i = 0; i < info.interfaceCount; i++) {
            UsbInterface iface = device.getInterface(i);
            if (i != 0) interfaces.append(';');
            interfaces.append(iface.getId()).append(',').append(iface.getAlternateSetting())
                .append(',').append(iface.getInterfaceClass()).append(',').append(iface.getInterfaceSubclass())
                .append(',').append(iface.getInterfaceProtocol()).append(',').append(iface.getEndpointCount());
        }
        return new String[] {id, Integer.toString(info.vendorId), Integer.toString(info.productId),
                info.productName == null ? info.deviceName : info.productName,
                serial == null ? "" : serial, info.deviceName, interfaces.toString()};
    }

    static synchronized void releaseTracker() {
        if (trackedContext == null) return;
        trackedContext.unregisterReceiver(attachments);
        trackedContext = null;
        for (String name : new ArrayList<>(attached.keySet())) remove(name);
    }

    private static synchronized Map<String, UsbDevice> current(UsbManager manager) {
        Context context = ALLBlueAndroidHost.requireContext();
        if (trackedContext != context) {
            releaseTracker();
            IntentFilter filter = new IntentFilter(UsbManager.ACTION_USB_DEVICE_ATTACHED);
            filter.addAction(UsbManager.ACTION_USB_DEVICE_DETACHED);
            ALLBlueAndroidHost.registerUnexportedReceiver(attachments, filter);
            trackedContext = context;
        }
        Map<String, UsbDevice> devices = manager.getDeviceList();
        for (String name : new ArrayList<>(attached.keySet())) {
            if (!devices.containsKey(name)) remove(name);
        }
        for (UsbDevice device : devices.values()) {
            String name = device.getDeviceName();
            Attachment item = attached.get(name);
            boolean arrival = item == null;
            if (arrival) {
                item = new Attachment();
                attached.put(name, item);
            }
            boolean permitted = manager.hasPermission(device);
            boolean newGrant = !arrival && permitted && !item.granted;
            item.row = describe(device, item.id, permitted);
            item.granted = permitted;
            if (nativeWatching && (arrival || newGrant)) devicesChanged(arrival ? ATTACHED : GRANTED, item.row);
        }
        return devices;
    }

    static synchronized String[] snapshot() {
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return new String[] { Integer.toString(UNSUPPORTED) };
        current(manager);
        List<String> rows = new ArrayList<>();
        rows.add("0");
        for (Attachment item : attached.values()) rows.addAll(Arrays.asList(item.row));
        return rows.toArray(new String[0]);
    }

    private static synchronized UsbDevice selected(UsbManager manager, String id) {
        for (UsbDevice device : current(manager).values()) {
            if (id.equals(attached.get(device.getDeviceName()).id)) return device;
        }
        return null;
    }

    interface GrantControl { int status(); }
    private static native int grantStatus();

    static int accessFromNative(String id, boolean interactive, long timeoutMillis, boolean controlled) {
        return access(id, interactive, timeoutMillis, controlled ? ALLBlueUsbBridge::grantStatus : null);
    }

    static int access(String id, boolean interactive, long timeoutMillis) {
        return access(id, interactive, timeoutMillis, null);
    }

    static int access(String id, boolean interactive, long timeoutMillis, GrantControl control) {
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return UNSUPPORTED;
        UsbDevice device = selected(manager, id);
        if (device == null) return NOT_FOUND;
        if (manager.hasPermission(device)) return 0;
        if (!interactive) return PERMISSION;
        int status = requestPermission(device, timeoutMillis, control);
        device = selected(manager, id);
        if (device == null) return NOT_FOUND;
        if (status != 0) return status;
        if (!manager.hasPermission(device)) return PERMISSION;
        return 0;
    }

    static synchronized int openSelected(String id) {
        UsbManager manager = ALLBlueAndroidHost.getUsbManager();
        if (manager == null) return UNSUPPORTED;
        UsbDevice device = selected(manager, id);
        if (device == null) return NOT_FOUND;
        int fd = openDeviceFd(device);
        if (fd < 0) return fd;
        boolean handedOff = false;
        try {
            if (selected(manager, id) == null) return NOT_FOUND;
            handedOff = true;
            return fd;
        } finally {
            if (!handedOff) closeConnection(fd);
        }
    }

    static int pendingIntentFlags() {
        return ALLBlueAndroidHost.mutablePendingIntentFlags(PendingIntent.FLAG_UPDATE_CURRENT);
    }

    static Intent permissionIntent(String action) {
        return ALLBlueAndroidHost.createExplicitPackageIntent(action);
    }

    static int awaitPermission(String action, long timeoutMillis, Runnable request)
            throws InterruptedException {
        return awaitPermission(action, null, timeoutMillis, request, null);
    }

    private static int awaitPermission(String action, UsbDevice selected, long timeoutMillis,
            Runnable request, GrantControl control) throws InterruptedException {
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
            if (control != null) {
                int status = control.status();
                if (status != 0) return status;
            }
            request.run();
            if (control == null) {
                Integer status = replies.poll(timeoutMillis, TimeUnit.MILLISECONDS);
                return status == null ? TIMEOUT : status;
            }
            long start = System.nanoTime();
            long budget = TimeUnit.MILLISECONDS.toNanos(timeoutMillis);
            while (true) {
                int status = control.status();
                if (status != 0) return status;
                long left = budget - (System.nanoTime() - start);
                Integer reply = replies.poll(Math.min(TimeUnit.MILLISECONDS.toNanos(25), Math.max(0, left)),
                        TimeUnit.NANOSECONDS);
                if (reply != null) return reply;
                if (left <= 0) return TIMEOUT;
            }
        } finally {
            context.unregisterReceiver(receiver);
        }
    }

    /** Call on a worker thread. Returns zero on success or a negative error code. */
    public static int requestPermission(UsbDevice device, long timeoutMillis) {
        return requestPermission(device, timeoutMillis, null);
    }

    private static int requestPermission(UsbDevice device, long timeoutMillis, GrantControl control) {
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
                        () -> manager.requestPermission(device, pending), control);
            } finally {
                pending.cancel();
            }
        } catch (SecurityException denied) {
            return PERMISSION;
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            return CANCELLED;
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
            int fd;
            try {
                fd = connection.getFileDescriptor();
            } catch (RuntimeException failure) {
                connection.close();
                throw failure;
            }
            return retain(fd, connection::close);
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
