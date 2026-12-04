# Preserve Android JNI bridge classes and callback methods invoked from liballblue.so.
-keep class io.allblue.android.ALLBlueAndroid { *; }
-keep class io.allblue.android.ALLBlueBluetoothAccess { *; }
-keep class io.allblue.android.ALLBluePermissionFragment { *; }
-keep class io.allblue.android.ALLBlueAndroidHost { *; }
-keep class io.allblue.android.ALLBlueBluetoothAccess { *; }
-keep class io.allblue.android.ALLBluePermissionFragment { *; }
-keep class io.allblue.android.ALLBlueAndroidHost$* { *; }
-keep class io.allblue.android.ALLBlueBleBridge { *; }
-keep class io.allblue.android.ALLBlueClassicBridge { *; }
-keep class io.allblue.android.ALLBlueNetBridge { *; }
-keep class io.allblue.android.ALLBlueWifiHotspotBridge { *; }
-keep class io.allblue.android.ALLBlueUsbBridge { *; }
-keep class io.allblue.android.ALLBlueUsbBridge$* { *; }
-keep class io.allblue.android.BleGattSession { *; }
-keep class io.allblue.android.BleGattTrackedWrite { *; }
-keep class io.allblue.android.BleGattTransport { *; }
-keep class io.allblue.android.BleGattTransport$* { *; }
-keep class io.allblue.android.ClassicRfcommTransport { *; }
-keep class io.allblue.android.ClassicRfcommTransport$* { *; }

# Preserve core JNI bridge classes and native entrypoints.
-keep class io.allblue.jni.** { *; }
-keep class io.allblue.core.ALLBlueException { *; }
-keep class io.allblue.core.ALLBlueException$* { *; }
-keep class io.allblue.core.FlowDecision { *; }
