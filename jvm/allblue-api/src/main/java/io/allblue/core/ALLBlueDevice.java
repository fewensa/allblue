package io.allblue.core;

import io.allblue.core.endpoint.*;

public final class ALLBlueDevice {
    private final String id;
    private final String name;
    private final Transport transport;
    private final DeviceDetail detail;

    public ALLBlueDevice(String id, String name, Transport transport, DeviceDetail detail) {
        this.id = id;
        this.name = name;
        this.transport = transport;
        this.detail = detail;
    }
    public String id() { return id; }
    public String name() { return name; }
    public Transport transport() { return transport; }
    public DeviceDetail detail() { return detail; }

    public Endpoint toEndpoint() {
        switch (transport) {
            case BLE: return BleEndpoint.builder(id).build();
            case CLASSIC: return ClassicEndpoint.builder(id).build();
            case USB:
                UsbDetail usb = (UsbDetail)detail;
                return UsbEndpoint.builder(usb.vid(), usb.pid()).interfaceNumber(usb.interfaceNumber())
                        .serialNumber(usb.serialNumber()).deviceId(id).build();
            case NET:
                NetDetail net = (NetDetail)detail;
                return net.protocol() == NetProtocol.TCP
                        ? TcpEndpoint.builder(net.host(), net.port()).bind(net.binding()).build()
                        : UdpEndpoint.builder(net.host(), net.port()).bind(net.binding()).build();
            case SERIAL:
                SerialDetail serial = (SerialDetail)detail;
                return SerialEndpoint.builder(serial.path()).vid(serial.vid()).pid(serial.pid()).build();
            default: throw new IllegalStateException("Unknown device transport");
        }
    }
}
