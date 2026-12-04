package io.allblue.core;

import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

public final class UsbDetail implements DeviceDetail {
    private final int vid;
    private final int pid;
    private final int interfaceNumber;
    private final String serialNumber;

    private final String deviceName;
    private final List<UsbInterfaceDescriptor> interfaces;

    public UsbDetail(int vid, int pid, int interfaceNumber, String serialNumber) {
        this(vid, pid, interfaceNumber, serialNumber, null, Collections.emptyList());
    }

    public UsbDetail(int vid, int pid, int interfaceNumber, String serialNumber,
                     String deviceName, List<UsbInterfaceDescriptor> interfaces) {
        this.deviceName = deviceName;
        this.interfaces = Collections.unmodifiableList(new ArrayList<>(interfaces));
        this.vid = vid;
        this.pid = pid;
        this.interfaceNumber = interfaceNumber;
        this.serialNumber = serialNumber;
    }
    public String deviceName() { return deviceName; }
    public List<UsbInterfaceDescriptor> interfaces() { return interfaces; }
    public int vid() { return vid; }
    public int pid() { return pid; }
    public int interfaceNumber() { return interfaceNumber; }
    public String serialNumber() { return serialNumber; }
}
