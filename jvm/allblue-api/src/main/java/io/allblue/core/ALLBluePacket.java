package io.allblue.core;

/** One inbound packet with optional canonical BLE source UUIDs. */
public final class ALLBluePacket {
    private final byte[] data;
    private final String serviceUuid;
    private final String characteristicUuid;

    private final PacketKind kind;
    private final String remoteIp;
    private final Integer remotePort;
    private final String source;

    public ALLBluePacket(byte[] data, String serviceUuid, String characteristicUuid) {
        this(data, serviceUuid, characteristicUuid, PacketKind.DATA, null, null, null);
    }

    public ALLBluePacket(byte[] data, String serviceUuid, String characteristicUuid,
            PacketKind kind, String remoteIp, Integer remotePort, String source) {
        this.kind = kind;
        this.remoteIp = remoteIp;
        this.remotePort = remotePort;
        this.source = source;

        this.data = data;
        this.serviceUuid = serviceUuid;
        this.characteristicUuid = characteristicUuid;
    }

    public PacketKind kind() { return kind; }
    public String remoteIp() { return remoteIp; }
    public Integer remotePort() { return remotePort; }
    public String source() { return source; }
    public byte[] data() { return data; }
    public String serviceUuid() { return serviceUuid; }
    public String characteristicUuid() { return characteristicUuid; }
}
