using System.Runtime.InteropServices;

namespace AllBlue.Internal;

// Variable-length borrowed records share a pinned arena. Enqueue performs no managed
// allocation. Owned pointers stay valid until the consumer copies that record.
internal abstract unsafe class EventQueue<T, TResult> : Doorbell where T : unmanaged
{
    private readonly byte[] arena = GC.AllocateArray<byte>(1024 * 1024, pinned: true);
    private readonly (T Value, long End)[] entries = new (T, long)[256];
    private int head, count;
    private long start, end;
    private bool oversized;

    protected abstract void Store(ref T item, ref FieldWriter fields);
    protected abstract TResult Copy(T item);

    internal void Publish(T borrowed)
    {
        lock (entries)
        {
            var measure = new FieldWriter(null);
            var sizing = borrowed;
            Store(ref sizing, ref measure);
            long length = (measure.Length + 7) & ~7L;
            if (length > arena.Length) oversized = true;
            else
            {
                int offset = (int)(end % arena.Length);
                if (offset + length > arena.Length) { end += arena.Length - offset; offset = 0; }
                while (count != 0 && (count == entries.Length || end + length - start > arena.Length))
                    Remove();
                fixed (byte* baseAddress = arena)
                {
                    var fields = new FieldWriter(baseAddress + offset);
                    Store(ref borrowed, ref fields);
                }
                end += length;
                entries[(head + count) % entries.Length] = (borrowed, end);
                count++;
            }
        }
        Ring();
    }

    private void Remove()
    {
        start = entries[head].End;
        head = (head + 1) % entries.Length;
        count--;
    }

    internal bool Take(out TResult result)
    {
        lock (entries)
        {
            if (oversized) throw new InvalidDataException("A native event exceeds the one MiB subscription buffer.");
            if (count != 0)
            {
                result = Copy(entries[head].Value);
                Remove();
                return true;
            }
        }
        result = default!;
        return false;
    }
}

internal unsafe ref struct FieldWriter(byte* destination)
{
    internal long Length { get; private set; }

    internal byte* Bytes(byte* input, nuint count)
    {
        if (input == null) return null;
        byte* output = destination == null ? null : destination + Length;
        if (output != null) Buffer.MemoryCopy(input, output, count, count);
        Length += (long)count;
        return output;
    }

    internal nint Text(nint input)
    {
        if (input == 0) return 0;
        var text = MemoryMarshal.CreateReadOnlySpanFromNullTerminated((byte*)input);
        return (nint)Bytes((byte*)input, (nuint)text.Length + 1);
    }

    internal T* Reserve<T>(nuint count) where T : unmanaged
    {
        if (count == 0) return null;
        Length = (Length + sizeof(nint) - 1) & ~(sizeof(nint) - 1L);
        var result = destination == null ? null : (T*)(destination + Length);
        Length += checked((long)count * sizeof(T));
        return result;
    }

    internal T* Array<T>(T* input, nuint count) where T : unmanaged
    {
        Length = (Length + sizeof(nint) - 1) & ~(sizeof(nint) - 1L);
        return (T*)Bytes((byte*)input, count * (nuint)sizeof(T));
    }

    internal nint* TextArray(nint* input, nuint count)
    {
        if (input == null) return null;
        nint* items = Array(input, count);
        for (nuint i = 0; i < count; i++)
        {
            var owned = Text(input[i]);
            if (items != null) items[i] = owned;
        }
        return items;
    }
}
