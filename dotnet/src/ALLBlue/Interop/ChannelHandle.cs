using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Interop;

internal sealed class SafeChannelHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    private GCHandle parser;
    internal SafeChannelHandle(nint value, GCHandle initial = default) : base(true)
    {
        SetHandle(value);
        parser = initial;
    }

    internal unsafe void SetFlow(CustomFlowConfig? config)
    {
        FlowParser.CheckReentry();
        lock (this)
        {
            ObjectDisposedException.ThrowIf(IsClosed || closing, this);
            if (parser.IsAllocated)
            {
                Errors.Check(Native.SetFlow(this, null));
                parser.Free();
            }
            if (config == null) return;
            var flow = FlowParser.Create(config, out var next);
            try { Errors.Check(Native.SetFlow(this, &flow)); }
            catch { next.Free(); throw; }
            parser = next;
        }
    }

    private volatile DisconnectReason? terminal;
    internal DisconnectReason? DisconnectReason
    {
        get
        {
            if (terminal is { } known) return known;
            try { return Native.ReadDisconnectReason(this); }
            catch (ObjectDisposedException) when (terminal != null) { return terminal; }
        }
    }

    internal void CloseChannel()
    {
        FlowParser.CheckReentry();
        lock (this)
        {
            if (IsClosed || closing) return;
            closing = true;
            try
            {
                Errors.Check(Native.Close(handle));
                try { terminal = Native.ReadDisconnectReason(this); }
                catch (EntryPointNotFoundException) { /* Legacy ABI has no terminal detail. */ }
            }
            finally { Dispose(); }
        }
    }
    private volatile bool closing;
    internal bool Open => !closing && !IsClosed;
    protected override bool ReleaseHandle()
    {
        Native.Free(handle); // Also closes and drains if the owner was finalized.
        if (parser.IsAllocated) parser.Free();
        return true;
    }
}

internal static unsafe class FlowParser
{
    [ThreadStatic] private static bool inParser;

    internal static void CheckReentry()
    {
        if (inParser) throw new InvalidOperationException("Channel lifetime changes are unavailable inside a flow parser.");
    }

    internal static FlowOptions Create(CustomFlowConfig config, out GCHandle context)
    {
        ArgumentNullException.ThrowIfNull(config.ParsePacket);
        context = GCHandle.Alloc(config.ParsePacket);
        return new FlowOptions { Size = (uint)sizeof(FlowOptions), Credits = config.InitialCredits,
            Mtu = config.InitialMtu, Parse = &Parse, Context = GCHandle.ToIntPtr(context) };
    }

    [UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]
    private static void Parse(byte* bytes, nuint count, int* credits, int* mtu, nint context)
    {
        bool previous = inParser;
        inParser = true;
        try
        {
            var parse = (CustomFlowParser)GCHandle.FromIntPtr(context).Target!;
            var decision = parse(new ReadOnlySpan<byte>(bytes, checked((int)count)));
            *credits = decision.CreditDelta;
            *mtu = decision.NewMtu;
        }
        catch { *credits = 0; *mtu = 0; }
        finally { inParser = previous; }
    }
}
