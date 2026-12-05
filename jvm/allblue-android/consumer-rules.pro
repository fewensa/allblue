# Kotlin/Java call sites keep native downcalls alive. Retain the JNI names
# and descriptor types of those downcalls that survive shrinking.
-keepclasseswithmembers,allowshrinking,includedescriptorclasses class io.allblue.jni.* {
    native <methods>;
}

# liballblue resolves these Android bridge methods during JNI_OnLoad.
-keep class io.allblue.android.ALLBlueBluetoothAccess {
    static int begin(int, int, java.lang.String, boolean);
    static int poll(int, int);
    static void release(int);
    static int lanAllowed(java.lang.String, long);
}
-keep class io.allblue.android.ALLBlueBleBridge {
    native <methods>;
    static java.lang.String[] getConnectedDevices();
    static java.lang.String startScan(long);
    static void stopScan(long);
    static java.lang.String connect(long, java.lang.String, int);
    static java.lang.String readCharacteristic(long, java.lang.String, java.lang.String);
    static java.lang.String enableNotifications(long, java.lang.String, java.lang.String);
    static java.lang.String writeCharacteristic(long, java.lang.String, java.lang.String, boolean, byte[]);
    static java.lang.String readRssi(long);
    static void closeConnection(long);
    static int adapterState();
}
-keep class io.allblue.android.BleGattTrackedWrite {
    static int submit(long, long, java.lang.String, java.lang.String, boolean, byte[]);
    static int await(long, long);
    static void release(long, long);
}
-keep class io.allblue.android.ALLBlueClassicBridge {
    native <methods>;
    static java.lang.String[] getBondedDevices();
    static java.lang.String startDiscovery(long);
    static void stopDiscovery(long);
    static java.lang.String connect(long, java.lang.String, java.lang.String, boolean, long);
    static int write(long, byte[]);
    static void closeConnection(long);
    static int preparePairing(java.lang.String, boolean, long);
}
-keep class io.allblue.android.ALLBlueUsbBridge {
    native <methods>;
    static java.lang.String[] snapshot();
    static int accessFromNative(java.lang.String, boolean, long, boolean);
    static int openSelected(java.lang.String);
    static void closeConnection(int);
    static void enableNativeEvents();
}
-keep class io.allblue.android.ALLBlueNetBridge {
    static int acquireLocks();
    static void releaseLocks();
    static java.lang.String[] interfacesDetailed();
    static int bindSocket(long, int);
}
-keep class io.allblue.android.ALLBlueWifiHotspotBridge {
    native <methods>;
    static java.lang.String[] scanDetailed(long);
    static java.lang.String[] currentDetailed();
    static java.lang.String[] connectDetailed(java.lang.String, boolean, java.lang.String, int, long, long);
    static int close(int);
    static java.lang.String[] matchingDetailed(java.lang.String, boolean);
    static java.lang.String[] selectedDetailed(long);
    static java.lang.String[] sessionDetailed(int);
    static java.lang.String[] borrowDetailed(java.lang.String, boolean);
}
-keep class io.allblue.android.ProcessNetworkBinding {
    static int acquireHandle(long);
    static int releaseHandle(int);
    static int acquireBorrowed(int);
    static void abandonHandle(int);
}

# Android can recreate this fragment from its saved class name.
-keep class io.allblue.android.ALLBluePermissionFragment { public <init>(); }

# liballblue_jni finds these records and callback interfaces by name.
-keep class io.allblue.jni.DeviceRecord {
    <init>(byte[][], int[], byte[], byte[][]);
    void advertisement(byte[], byte[], int);
    void manufacturer(int, byte[]);
    void serviceData(byte[], byte[]);
}
-keep class io.allblue.jni.NativeFailure { <init>(int, byte[]); }
-keep class io.allblue.jni.AccessRecord {
    <init>(int, byte[], byte[]);
    <init>(int, byte[], byte[], byte[]);
}
-keep class io.allblue.jni.PairingRecord { <init>(long, int, int, byte[], byte[]); }

-keep,includedescriptorclasses class io.allblue.jni.Events {
    void packet(int, byte[]);
    void receivedPacket(byte[], java.lang.String, java.lang.String);
    void receivedPacket(byte[], java.lang.String, java.lang.String, int, java.lang.String, int, java.lang.String);
    void complete();
    void state(int);
    long flow(byte[]);
    void device(io.allblue.jni.DeviceRecord);
}
-keepclassmembers class * extends io.allblue.jni.Events {
    void packet(int, byte[]);
    void receivedPacket(byte[], java.lang.String, java.lang.String);
    void receivedPacket(byte[], java.lang.String, java.lang.String, int, java.lang.String, int, java.lang.String);
    void complete();
    void state(int);
    long flow(byte[]);
    void device(io.allblue.jni.DeviceRecord);
}
-keep interface io.allblue.jni.NetNative$Listener {
    void receive(byte[][], long[], byte[], byte[][], byte[][]);
    void finished(int, byte[]);
}
-keepclassmembers class * implements io.allblue.jni.NetNative$Listener {
    void receive(byte[][], long[], byte[], byte[][], byte[][]);
    void finished(int, byte[]);
}
-keepclassmembers class * implements io.allblue.jni.CustomNative$Adapter {
    int attach(long);
    void detach(long);
    int maxPacketSize();
    boolean ready();
    int write(byte[], long, int[]);
    int close();
    int readGatt(java.lang.String, java.lang.String, long, byte[]);
    int profile(java.lang.String[], int[]);
    int limits(int, int[]);
}
