package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import io.allblue.jni.*;
import java.nio.charset.StandardCharsets;
import java.time.Duration;
import java.util.Arrays;
import java.util.concurrent.*;
import java.util.function.Supplier;

final class Desktop {
    static final ExecutorService IO = Executors.newCachedThreadPool(job -> {
        Thread thread = new Thread(job, "allblue-io");
        thread.setDaemon(true);
        return thread;
    });

    static long millis(Duration timeout) {
        if (timeout.isNegative() || timeout.compareTo(Duration.ofMillis(0xffff_ffffL)) > 0)
            throw new IllegalArgumentException("Invalid timeout");
        return timeout.toMillis();
    }

    static <T> T call(Supplier<T> operation) {
        try { return operation.get(); }
        catch (NativeFailure e) { throw ALLBlueException.fromStatus(e.code, e.getMessage()); }
    }

    private static final ThreadLocal<Boolean> IN_PARSER = new ThreadLocal<>();

    static void requireOutsideParser() {
        if (Boolean.TRUE.equals(IN_PARSER.get()))
            throw new IllegalStateException("A flow parser cannot wait for callback shutdown");
    }

    static Events parser(CustomFlowConfig config) {
        if (config == null) return null;
        return new Events() {
            @Override public long flow(byte[] data) {
                Boolean previous = IN_PARSER.get();
                IN_PARSER.set(true);
                try {
                    FlowDecision decision = config.parser().parse(data);
                    return ((long)decision.creditDelta() << 32) | Integer.toUnsignedLong(decision.newMtu());
                } finally {
                    if (previous == null) IN_PARSER.remove();
                    else IN_PARSER.set(previous);
                }
            }
        };
    }

    static ALLBlueDevice device(DeviceRecord record) {
        String[] t = record.text;
        int[] n = record.numbers;
        Transport transport = Transport.values()[n[0]];
        DeviceDetail detail;
        switch (transport) {
            case BLE: detail = bleDetail(record); break;
            case CLASSIC: detail = new ClassicDetail(n[3] != 0, n[1], Arrays.asList(record.services)); break;
            case USB:
                java.util.List<UsbInterfaceDescriptor> interfaces = new java.util.ArrayList<>();
                for (int i = 8; i < n.length; i += 6)
                    interfaces.add(new UsbInterfaceDescriptor(n[i], n[i+1], n[i+2], n[i+3], n[i+4], n[i+5]));
                detail = new UsbDetail(n[4], n[5], n[6], t[2], t[3], interfaces);
                break;
            case SERIAL: detail = new SerialDetail(t[3] == null ? t[0] : t[3], n[4], n[5], t[2]); break;
            default: throw new IllegalArgumentException("Unknown device transport");
        }
        return new ALLBlueDevice(t[0], t[1], transport, detail);
    }

    private static BleDetail bleDetail(DeviceRecord record) {
        int[] n = record.numbers;
        if (record.manufacturerRecords == null)
            return new BleDetail(n[1], n[2] != 0, n[7], record.manufacturerData, Arrays.asList(record.services));
        java.util.List<BleDetail.ManufacturerRecord> records = new java.util.ArrayList<>();
        for (int i = 0; i < record.manufacturerRecords.size(); i++)
            records.add(new BleDetail.ManufacturerRecord(record.companyIds.get(i), record.manufacturerRecords.get(i)));
        return new BleDetail(n[1], n[2] != 0, n[7], record.manufacturerData, Arrays.asList(record.services),
                record.localName, record.address, record.txPowerDbm, records, record.serviceData);
    }

    static long open(Endpoint endpoint) {
        return open(endpoint, 0, false);
    }

    static long open(Endpoint endpoint, long control, boolean interactive) {
        return endpointOperation(endpoint, control, interactive, 0);
    }

    static long endpointOperation(Endpoint endpoint, long control, boolean interactive, int operation) {
        return endpointOperation(endpoint, control, interactive, operation, 0);
    }

    static long endpointOperation(Endpoint endpoint, long control, boolean interactive, int operation, long dialog) {
        if (endpoint instanceof TcpEndpoint) return Net.endpointOperation((TcpEndpoint)endpoint, control, interactive, operation);
        if (endpoint instanceof UdpEndpoint) return Net.endpointOperation((UdpEndpoint)endpoint, control, interactive, operation);
        String[] text = new String[5];
        int[] options = new int[9];
        if (endpoint instanceof BleEndpoint) {
            return NativeBleChannel.endpointOperation((BleEndpoint)endpoint, control, interactive, operation);
        } else if (endpoint instanceof ClassicEndpoint) {
            ClassicEndpoint e = (ClassicEndpoint)endpoint;
            text[0] = e.deviceId(); text[1] = e.sppUuid(); text[2] = e.mfiProtocol();
            options[2] = e.rfcommChannel() == null ? 0 : e.rfcommChannel();
            options[1] = e.overflowPolicy().ordinal();
            options[0] = e.secure() ? 1 : 0;
            options[7] = (int)millis(e.connectTimeout());
            options[8] = e.ringCapacity();
        } else if (endpoint instanceof UsbEndpoint) {
            UsbEndpoint e = (UsbEndpoint)endpoint;
            text[0] = e.serialNumber();
            text[1] = e.deviceId();
            options = new int[]{e.vid(), e.pid(), e.interfaceNumber(), e.inEndpoint(), e.outEndpoint(),
                    e.backend().ordinal(), e.androidFd(), (int)millis(e.openTimeout()), e.ringCapacity(),
                    e.configurationValue() == null ? -1 : e.configurationValue(),
                    e.alternateSetting() == null ? -1 : e.alternateSetting(),
                    e.detachKernelDriver() == null ? 0 : (e.detachKernelDriver() ? 1 : -1), e.zeroLengthInPolicy().ordinal()};
        } else if (endpoint instanceof SerialEndpoint) {
            SerialEndpoint e = (SerialEndpoint)endpoint;
            text[0] = e.path();
            options = new int[]{e.baudRate(), e.dataBits(), e.parity().ordinal(), e.stopBits().ordinal() + 1,
                    e.flowControl().ordinal(), e.vid(), e.pid(), 0, e.ringCapacity(), e.androidFd()};
        } else throw new IllegalArgumentException("Unknown endpoint type");
        byte[][] utf8 = new byte[text.length][];
        for (int i = 0; i < text.length; i++) {
            if (text[i] != null) utf8[i] = text[i].getBytes(StandardCharsets.UTF_8);
        }
        if (dialog != 0) return CoreNative.classicPairing(utf8, options, dialog);
        return operation == 0
                ? CoreNative.openControlled(endpoint.transport().code(), utf8, options, null, 0, 0, control, interactive)
                : CoreNative.endpointAccess(endpoint.transport().code(), utf8, options, control, interactive, operation);
    }
}
