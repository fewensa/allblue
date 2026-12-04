package io.allblue.core;

/** Numeric interface fields available before the attachment's device grant. */
public final class UsbInterfaceDescriptor {
    public final int number, alternateSetting, classCode, subclassCode, protocolCode, endpointCount;
    public UsbInterfaceDescriptor(int number, int alternateSetting, int classCode, int subclassCode,
                                  int protocolCode, int endpointCount) {
        this.number = number;
        this.alternateSetting = alternateSetting;
        this.classCode = classCode;
        this.subclassCode = subclassCode;
        this.protocolCode = protocolCode;
        this.endpointCount = endpointCount;
    }
}
