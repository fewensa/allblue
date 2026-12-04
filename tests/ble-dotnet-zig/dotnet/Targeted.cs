using AllBlue;

internal static class Targeted
{
    internal static async Task Verify(ALLBlueChannel channel, CancellationToken ct)
    {
        var command = new BleWriteTarget("fff6", WithResponse: false);
        var request = new BleWriteTarget("fff6", WithResponse: true);
        int submitted = 0;
        byte[] payload = Enumerable.Repeat((byte)0x5A, 4096).ToArray();
        var active = channel.WriteReportAsync(payload, command, () => submitted++, WriteMode.Chunked, ct);
        if (channel.ReadExact(1, TimeSpan.FromSeconds(3))[0] != 0xA7)
            throw new Exception("Missing first targeted command");
        var queued = channel.WriteReportAsync(new byte[] { 0xEE }, request, ct: ct);
        channel.CancelWrites();
        var stopped = await active;
        var stale = await queued;
        if (stopped.Outcome != WriteOutcome.Cancelled || stopped.ConfirmedBytes == 0 ||
            stopped.SubmittedUnknownBytes != 0 || stopped.UnsubmittedBytes == 0 || stopped.ConfirmedBytes + stopped.UnsubmittedBytes != (nuint)payload.Length ||
            stale.Outcome != WriteOutcome.Cancelled || stale.UnsubmittedBytes != 1 || submitted != 0)
            throw new Exception("Targeted BLE cancellation lost progress or submitted a stale write");

        byte[] receipt = [0xA1, (byte)(stopped.ConfirmedBytes & 0xFF), (byte)(stopped.ConfirmedBytes >> 8)];
        var ack = channel.WriteReport(receipt, request, () => submitted++);
        if (ack.Outcome != WriteOutcome.Success || ack.Confirmation != WriteConfirmation.PeerAcknowledged ||
            ack.ConfirmedBytes != (nuint)receipt.Length || ack.ObservesSubmission || submitted != 0)
            throw new Exception("Unexpected targeted BLE request confirmation");
        var accepted = await channel.WriteReportAsync(new byte[] { 0xC1 }, command, () => submitted++, ct: ct);
        if (accepted.Outcome != WriteOutcome.Success || accepted.Confirmation != WriteConfirmation.OsAccepted ||
            accepted.ConfirmedBytes != 1 || !accepted.ObservesSubmission || submitted != 1)
            throw new Exception("Unexpected targeted BLE command confirmation");
    }
}
