#!/usr/bin/env python3
"""Check that packaged consumer rules preserve JNI lookups after R8."""

from pathlib import Path
import re
import subprocess
import sys
import tempfile
import zipfile


ANDROID = "io.allblue.android."
JNI = "io.allblue.jni."
LOOKUPS = {
    ANDROID + "ALLBlueBluetoothAccess": ("begin", "poll", "release", "lanAllowed"),
    ANDROID + "ALLBlueBleBridge": (
        "getConnectedDevices", "startScan", "stopScan", "connect", "readCharacteristic",
        "enableNotifications", "writeCharacteristic", "readRssi", "closeConnection", "adapterState",
    ),
    ANDROID + "BleGattTrackedWrite": ("submit", "await", "release"),
    ANDROID + "ALLBlueClassicBridge": (
        "getBondedDevices", "startDiscovery", "stopDiscovery", "connect", "write",
        "closeConnection", "preparePairing",
    ),
    ANDROID + "ALLBlueUsbBridge": (
        "snapshot", "accessFromNative", "openSelected", "closeConnection", "enableNativeEvents",
    ),
    ANDROID + "ALLBlueNetBridge": ("acquireLocks", "releaseLocks", "interfacesDetailed", "bindSocket"),
    ANDROID + "ALLBlueWifiHotspotBridge": (
        "scanDetailed", "currentDetailed", "connectDetailed", "close", "matchingDetailed",
        "selectedDetailed", "sessionDetailed", "borrowDetailed",
    ),
    ANDROID + "ProcessNetworkBinding": (
        "acquireHandle", "releaseHandle", "acquireBorrowed", "abandonHandle",
    ),
    ANDROID + "ALLBluePermissionFragment": ("<init>",),
    JNI + "DeviceRecord": ("<init>", "advertisement", "manufacturer", "serviceData"),
    JNI + "NativeFailure": ("<init>",),
    JNI + "AccessRecord": ("<init>",),
    JNI + "PairingRecord": ("<init>",),
    JNI + "Events": ("packet", "receivedPacket", "complete", "state", "flow", "device"),
    JNI + "NetNative$Listener": ("receive", "finished"),
}


# These overloads are called from Java only. JNI resolves the other signatures.
JAVA_OVERLOADS = {
    (ANDROID + "ALLBlueBleBridge", "connect", "(JLjava/lang/String;)Ljava/lang/String;"),
    (ANDROID + "ALLBlueNetBridge", "bindSocket", "(Landroid/net/Network;I)I"),
}


def methods(jar, name):
    text = subprocess.check_output(["javap", "-classpath", jar, "-p", "-s", name], text=True)
    for declaration, descriptor in re.findall(r"^  (.+)\(.*\);\n +descriptor: (\S+)", text, re.M):
        method = declaration.split()[-1]
        yield ("<init>" if method == name else method, descriptor, "native" in declaration.split())


def verify(aar, rules, android_jar, r8_jar):
    with tempfile.TemporaryDirectory() as temp, zipfile.ZipFile(aar) as package:
        work = Path(temp)
        packaged = package.read("proguard.txt").decode()
        if packaged.strip() != Path(rules).read_text().strip():
            raise ValueError("AAR proguard.txt differs from the SDK consumer rules")
        classes = work / "classes.jar"
        classes.write_bytes(package.read("classes.jar"))
        source = work / "Consumer.java"
        source.write_text("""
import io.allblue.jni.CoreNative;
import io.allblue.jni.Events;
public final class Consumer extends Events {
    public static long open() { return CoreNative.loopback(); }
    public static int transports() { return CoreNative.supportedTransports(); }
    @Override public void packet(int id, byte[] data) {}
}
""")
        subprocess.run(["javac", "--release", "11", "-cp", classes, source], check=True)
        config = work / "consumer.pro"
        usage = work / "usage.txt"
        # Class-file mode retains JVM lambda bootstraps that DEX desugaring removes.
        config.write_text(packaged + "\n-dontwarn java.lang.invoke.LambdaMetafactory\n"
                          f"-printusage {usage}\n-keep class Consumer {{ *; }}\n")
        output = work / "shrunk.jar"
        subprocess.run([
            "java", "-cp", r8_jar, "com.android.tools.r8.R8", "--release", "--classfile",
            "--lib", android_jar, "--pg-conf", config, "--output", output, classes,
            work / "Consumer.class",
        ], check=True)

        for name, callbacks in LOOKUPS.items():
            previous = set(methods(classes, name))
            retained = set(methods(output, name))
            for callback in callbacks:
                expected = {method for method in previous if method[0] == callback
                            and (name, method[0], method[1]) not in JAVA_OVERLOADS}
                if not expected:
                    raise ValueError(f"Missing original JNI declaration for {name}.{callback}")
                if not expected <= retained:
                    raise ValueError(f"R8 removed or renamed {name}.{callback}: {expected - retained}")
            native = {method for method in previous if method[2]}
            if not native <= retained:
                raise ValueError(f"R8 changed native declarations on {name}: {native - retained}")
        for name, method in (
            (JNI + "CoreNative", ("loopback", "()J", True)),
            (JNI + "CoreNative", ("supportedTransports", "()I", True)),
            (JNI + "AccessRecord", ("<init>", "(I[B[B[B)V", False)),
            (JNI + "NativeLibraryLoader", ("bind", "([BZ)V", True)),
            ("Consumer", ("packet", "(I[B)V", False)),
        ):
            if method not in set(methods(output, name)):
                raise ValueError(f"R8 changed {name}.{method[0]}{method[1]}")
        removed = set(usage.read_text().splitlines())
        for name in (
            ANDROID + "ALLBlueAndroid",
            "io.allblue.core.endpoint.UsbEndpoint",
            "io.allblue.core.endpoint.SerialEndpoint",
            "io.allblue.core.endpoint.ClassicEndpoint",
        ):
            if name not in removed:
                raise ValueError(f"R8 did not report unused Android wrapper: {name}")
        print("AAR consumer rules preserve JNI methods and shrink unused Android wrappers")


if __name__ == "__main__":
    verify(*sys.argv[1:])
