package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.BleEndpoint;
import java.util.*;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;

class BleAdvertisementTest {
    @Test void copiedFramesAndServiceDataRetainDuplicatesAndAbsence() {
        byte[] first = {2, 21, 0, -1}, service = {0, 100};
        List<BleDetail.ManufacturerRecord> frames = new ArrayList<>();
        frames.add(new BleDetail.ManufacturerRecord(76, first));
        frames.add(new BleDetail.ManufacturerRecord(4660, new byte[]{0, -128}));
        frames.add(new BleDetail.ManufacturerRecord(76, new byte[]{16, 0}));
        BleDetail detail = new BleDetail(-55, true, 76, first, Collections.emptyList(), "Tag 17", null, -9,
                frames, Collections.singletonMap("180f", service));
        ALLBlueDevice device = new ALLBlueDevice("opaque-peripheral-id", "Stored sensor", Transport.BLE, detail);
        first[0] = 9;
        service[0] = 9;
        frames.clear();
        detail.serviceData().get("180f")[1] = 9;
        detail.manufacturerRecords().get(0).data()[0] = 9;
        assertEquals(device.id(), ((BleEndpoint)device.toEndpoint()).deviceId());
        assertEquals("Tag 17", detail.localName());
        assertNull(detail.address());
        assertEquals(Integer.valueOf(-9), detail.txPowerDbm());
        assertArrayEquals(new byte[]{0, 100}, detail.serviceData().get("180f"));
        assertArrayEquals(new byte[]{2, 21, 0, -1}, detail.manufacturerData());
        assertArrayEquals(detail.manufacturerData(), detail.manufacturerRecords().get(0).data());
        assertEquals(3, detail.manufacturerRecords().size());
        assertEquals(76, detail.manufacturerRecords().get(2).companyId());
        BleDetail missing = new BleDetail(0, false, 0, new byte[0], Collections.emptyList());
        assertNull(missing.txPowerDbm());
        assertTrue(missing.manufacturerRecords().isEmpty());
    }
}
