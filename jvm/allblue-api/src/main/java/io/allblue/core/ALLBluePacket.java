package io.allblue.core;

/** One inbound packet with optional canonical BLE source UUIDs. */
public final class ALLBluePacket {
    private final byte[] data;
    private final String serviceUuid;
    private final String characteristicUuid;

    public ALLBluePacket(byte[] data, String serviceUuid, String characteristicUuid) {
        this.data = data;
        this.serviceUuid = serviceUuid;
        this.characteristicUuid = characteristicUuid;
    }

    public byte[] data() { return data; }
    public String serviceUuid() { return serviceUuid; }
    public String characteristicUuid() { return characteristicUuid; }
}
