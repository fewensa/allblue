using System.Runtime.InteropServices;
using AllBlue.Interop;
using Xunit;

namespace AllBlue.Tests;

public unsafe class DiscoveryBufferTests
{
    [Fact]
    public void BorrowedStringsAndManufacturerBytesSurviveReuseAndWrap()
    {
        using var events = new DiscoveryEvents();
        byte[] id = "device\0"u8.ToArray();
        byte[] service = "service\0"u8.ToArray();
        byte[] data = new byte[7001];
        fixed (byte* idPtr = id, servicePtr = service, dataPtr = data)
        {
            nint* services = stackalloc nint[1] { (nint)servicePtr };
            var raw = new DeviceInfo { Size = (uint)sizeof(DeviceInfo), Id = (nint)idPtr, Transport = Transport.Ble,
                Services = services, ServiceCount = 1, Manufacturer = dataPtr, ManufacturerLength = (nuint)data.Length,
                Company = 0x1234, Rssi = -42, Connectable = 1 };
            for (int i = 0; i < 600; i++)
            {
                data[0] = (byte)i;
                events.Publish(new DiscoveryRecord { Device = raw });
            }
            id[0] = service[0] = data[0] = 0;
        }
        int count = 0;
        byte last = 0;
        while (events.Take(out var item))
        {
            Assert.Equal("device", item.Id);
            var ble = Assert.IsType<DeviceDetail.BleDetail>(item.Detail);
            Assert.Equal("service", Assert.Single(ble.ServiceUuids));
            var company = Assert.Single(ble.ManufacturerData);
            Assert.Equal(0x1234, company.CompanyId);
            if (count != 0) Assert.Equal((byte)(last + 1), company.Data[0]);
            last = company.Data[0];
            count++;
        }
        Assert.InRange(count, 100, 256);
        Assert.Equal(unchecked((byte)599), last);
    }
}
