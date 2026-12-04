using AllBlue.Internal;
using AllBlue.Interop;

namespace AllBlue;

public sealed partial class ALLBlueChannel : Stream, IAsyncDisposable
{
    private readonly SafeChannelHandle handle;
    internal ALLBlueChannel(SafeChannelHandle handle, bool hasBle = false)
    {
        this.handle = handle;
        Ble = hasBle ? new BleChannel(handle) : null;
    }

    public BleChannel? Ble { get; }

    public NetInfo? NetInfo { get; internal init; }

    public ConnectionState State
    {
        get
        {
            if (handle.IsClosed) return ConnectionState.Disconnected;
            try { return Native.State(handle); }
            catch (ObjectDisposedException) { return ConnectionState.Disconnected; }
        }
    }
    public int MaxPacketSize => checked((int)Native.MaxPacketSize(handle));
    public override bool CanRead => handle.Open;
    public override bool CanWrite => handle.Open;
    public override bool CanSeek => false;
    public override long Length => throw new NotSupportedException();
    public override long Position { get => throw new NotSupportedException(); set => throw new NotSupportedException(); }
    public override long Seek(long offset, SeekOrigin origin) => throw new NotSupportedException();
    public override void SetLength(long value) => throw new NotSupportedException();
    public override void Flush() => ObjectDisposedException.ThrowIf(!handle.Open, this);

    public override void Write(byte[] buffer, int offset, int count) => Write(buffer.AsSpan(offset, count));
    public override void Write(ReadOnlySpan<byte> buffer) => Write(buffer, WriteMode.Default);
    public void Write(byte[] buffer, WriteMode mode = WriteMode.Default) => Write(buffer.AsSpan(), mode);
    public void Write(ReadOnlyMemory<byte> buffer, WriteMode mode = WriteMode.Default) => Write(buffer.Span, mode);
    public unsafe void Write(ReadOnlySpan<byte> buffer, WriteMode mode)
    {
        fixed (byte* p = buffer) Errors.Check(Native.Write(handle, p, (nuint)buffer.Length, mode));
    }
    public override Task WriteAsync(byte[] buffer, int offset, int count, CancellationToken ct)
        => WriteAsync(buffer.AsMemory(offset, count), WriteMode.Default, ct).AsTask();
    public override ValueTask WriteAsync(ReadOnlyMemory<byte> buffer, CancellationToken ct = default)
        => WriteAsync(buffer, WriteMode.Default, ct);
    public ValueTask WriteAsync(byte[] buffer, WriteMode mode = WriteMode.Default, CancellationToken ct = default)
        => WriteAsync(buffer.AsMemory(), mode, ct);
    public async ValueTask WriteAsync(ReadOnlyMemory<byte> buffer, WriteMode mode, CancellationToken ct = default)
    {
        ct.ThrowIfCancellationRequested();
        PreparedWrite ticket;
        try { ticket = PreparedWrite.Reserve(handle); }
        catch (EntryPointNotFoundException)
        {
            // Legacy assets implement the original stream write without write tickets.
            await Task.Run(() => Write(buffer.Span, mode), ct).ConfigureAwait(false);
            return;
        }
        using (ticket)
        {
            var report = await Task.Run(() => ReportInterop.Write(handle, buffer.Span, null, mode, ticket), ct)
                .ConfigureAwait(false);
            if (report.Error is { } code) Errors.Throw((int)code, report.Diagnostic ?? code.ToString(), ct);
        }
    }

    public override int Read(byte[] buffer, int offset, int count) => Read(buffer.AsSpan(offset, count));
    public override int Read(Span<byte> buffer) => ReadCore(buffer, new(Timeout.InfiniteTimeSpan), default, eof: true);
    public int Read(Span<byte> buffer, TimeSpan timeout) => ReadCore(buffer, new(timeout), default);
    public byte[] Read(int maxBytes, TimeSpan timeout)
    {
        byte[] bytes = new byte[maxBytes];
        return bytes.AsSpan(0, Read(bytes, timeout)).ToArray();
    }
    private unsafe int ReadCore(Span<byte> buffer, ReadDeadline deadline, CancellationToken ct, bool eof = false)
    {
        fixed (byte* p = buffer)
        {
            while (true)
            {
                int status = Native.Read(handle, p, (nuint)buffer.Length, (uint)deadline.Next(ct), out var count);
                if (status == -5 && eof) return 0;
                if (status == -4 && deadline.Retry) continue;
                Errors.Check(status, ct);
                return checked((int)count);
            }
        }
    }
    public override Task<int> ReadAsync(byte[] buffer, int offset, int count, CancellationToken ct)
        => ReadAsync(buffer.AsMemory(offset, count), ct).AsTask();
    public override ValueTask<int> ReadAsync(Memory<byte> buffer, CancellationToken ct = default)
        => new(Task.Run(() => ReadCore(buffer.Span, new(Timeout.InfiniteTimeSpan), ct, eof: true), ct));
    public ValueTask<int> ReadAsync(Memory<byte> buffer, TimeSpan timeout, CancellationToken ct = default)
        => new(Task.Run(() => ReadCore(buffer.Span, new(timeout), ct), ct));
    public async ValueTask<byte[]> ReadAsync(int maxBytes, TimeSpan timeout, CancellationToken ct = default)
    {
        byte[] bytes = new byte[maxBytes];
        int n = await ReadAsync(bytes, timeout, ct).ConfigureAwait(false);
        return bytes.AsSpan(0, n).ToArray();
    }

    public unsafe void ReadExact(Span<byte> buffer, TimeSpan timeout)
    {
        fixed (byte* p = buffer)
            Errors.Check(Native.ReadExact(handle, p, (nuint)buffer.Length, (uint)new ReadDeadline(timeout).Next(default)));
    }
    public byte[] ReadExact(int length, TimeSpan timeout)
    {
        byte[] bytes = new byte[length];
        ReadExact(bytes, timeout);
        return bytes;
    }
    public ValueTask ReadExactAsync(Memory<byte> buffer, TimeSpan timeout, CancellationToken ct = default)
        => new(Task.Run(() =>
        {
            if (!ct.CanBeCanceled) { ReadExact(buffer.Span, timeout); return; }
            var deadline = new ReadDeadline(timeout);
            while (!buffer.IsEmpty) buffer = buffer[ReadCore(buffer.Span, deadline, ct)..];
        }, ct));
    public async ValueTask<byte[]> ReadExactAsync(int length, TimeSpan timeout, CancellationToken ct = default)
    {
        byte[] bytes = new byte[length];
        await ReadExactAsync(bytes, timeout, ct).ConfigureAwait(false);
        return bytes;
    }

    public unsafe int TryRead(Span<byte> buffer)
    {
        fixed (byte* p = buffer)
        {
            Errors.Check(Native.TryRead(handle, p, (nuint)buffer.Length, out var count));
            return checked((int)count);
        }
    }
    public byte[] TryRead(int maxBytes = 4096)
    {
        var bytes = new byte[maxBytes];
        return bytes.AsSpan(0, TryRead(bytes)).ToArray();
    }

    public unsafe void Write(ReadOnlySpan<byte> buffer, bool? withResponse, string? characteristicUuid = null,
        WriteMode mode = WriteMode.Default)
    {
        using var scope = new OpenChannel();
        nint uuid = scope.Text(characteristicUuid);
        fixed (byte* data = buffer)
            Errors.Check(Native.WriteCharacteristic(handle, uuid, withResponse switch { true => 1, false => 0, null => -1 },
                mode, data, (nuint)buffer.Length));
    }

    public void CheckTerminalError() => Errors.Check(Native.TerminalError(handle));
    public void ClearReadBuffer() => Errors.Check(Native.Clear(handle));
    public void SetCustomFlow(CustomFlowConfig? flow) => handle.SetFlow(flow);
    protected override void Dispose(bool disposing)
    {
        if (disposing) handle.CloseChannel();
        base.Dispose(disposing);
    }
    public override ValueTask DisposeAsync() { Close(); return ValueTask.CompletedTask; }
}
