using AllBlue.Interop;
using Xunit;

namespace AllBlue.Tests;

public unsafe class AdvertisementTests
{
    [Fact]
    public void QueuedAdvertisementOwnsAllBorrowedFields()
    {
        using var queue = new DiscoveryEvents();
        byte* name = stackalloc byte[] { 84, 97, 103, 0, 0, 88, 0 };
        byte* uuid = stackalloc byte[] { 49, 56, 48, 102, 0 };
        byte* payload = stackalloc byte[] { 2, 21, 0, 255, 0, 128, 16, 0, 0, 100 };
        var frames = stackalloc ManufacturerFrame[] {
            new() { CompanyId = 76, Data = payload, Length = 4 },
            new() { CompanyId = 4660, Data = payload + 4, Length = 2 },
            new() { CompanyId = 76, Data = payload + 6, Length = 2 }
        };
        var services = new ServiceFrame { Uuid = uuid, UuidLength = 4, Data = payload + 8, Length = 2 };
        queue.Publish(new DiscoveryRecord
        {
            Device = new DeviceInfo { Id = (nint)uuid, Name = (nint)name, Transport = Transport.Ble },
            Advertisement = new Advertisement
            {
                Info = new() { ManufacturerCount = 3, Metadata = new() {
                    LocalName = (nint)name, HasTxPower = 1, TxPower = -9, ServiceCount = 1 } },
                Manufacturers = frames, Services = &services
            }
        });
        queue.Publish(new DiscoveryRecord
        {
            Device = new DeviceInfo { Id = (nint)name, Transport = Transport.Ble }
        });
        new Span<byte>(payload, 10).Clear();
        new Span<byte>(uuid, 4).Clear();
        new Span<byte>(name, 4).Clear();

        Assert.True(queue.Take(out var device));
        Assert.Equal("Tag", device.Name);
        var ble = Assert.IsType<DeviceDetail.BleDetail>(device.Detail);
        Assert.Equal("Tag", ble.LocalName);
        Assert.Null(ble.Address);
        Assert.Equal((short)-9, ble.TxPowerDbm);
        Assert.Equal(new ushort[] { 76, 4660, 76 }, ble.ManufacturerData.Select(x => x.CompanyId));
        Assert.Equal(new byte[] { 2, 21, 0, 255 }, ble.ManufacturerData[0].Data);
        Assert.Equal(new byte[] { 0, 128 }, ble.ManufacturerData[1].Data);
        Assert.Equal(new byte[] { 16, 0 }, ble.ManufacturerData[2].Data);
        Assert.Equal(new byte[] { 0, 100 }, ble.ServiceData["180f"].ToArray());
        Assert.True(queue.Take(out var next));
        Assert.Equal("Tag", next.Id);
        Assert.Null(next.Name);
    }
}
