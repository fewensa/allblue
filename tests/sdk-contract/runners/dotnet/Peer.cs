using System.Reflection;
using System.Runtime.InteropServices;
using AllBlue;
using AllBlue.Hid;

internal sealed class Peer
{
    private const string Lib = "contract_peer";
    private nint peer;

    // Both SDKs own their handles after construction. Their internal constructors
    // are intentionally unavailable to normal application code.
    static T Construct<T>(params object[] args) => (T)Activator.CreateInstance(typeof(T),
        BindingFlags.NonPublic | BindingFlags.Instance, null, args, null)!;

    internal ALLBlueChannel Channel(int capacity, int mode, int mtu, bool fallback)
    {
        if (fallback) mode = contract_missing_ff03_mode();
        Check(allblue_contract_peer_open((nuint)capacity, mode, (nuint)mtu, out peer, out var raw));
        var type = typeof(ALLBlueChannel).Assembly.GetType("AllBlue.Interop.SafeChannelHandle", true)!;
        var safe = Activator.CreateInstance(type, BindingFlags.NonPublic | BindingFlags.Instance,
            null, [raw, default(GCHandle)], null)!;
        return Construct<ALLBlueChannel>(safe, false);
    }

    internal ALLBlueHidDevice Hid(int features)
    {
        Check(contract_open_hid(features, out peer, out var raw));
        return Construct<ALLBlueHidDevice>(raw);
    }

    static void Check(int status)
    {
        if (status != 0) throw new InvalidOperationException($"Peer returned {status}");
    }
    internal void Join() { if (peer != 0) contract_join(peer); }
    internal void Free() { if (peer != 0) contract_free(peer); }

    internal void Control(string op, string[] a)
    {
        int First() => int.Parse(a[0]);
        switch (op)
        {
            case "PEER_TX_RULE": allblue_contract_peer_set_tx_rule(peer, First(), int.Parse(a[1]), 0); return;
            case "PEER_READY": allblue_contract_peer_set_write_ready(peer, First()); return;
            case "PEER_SCHEDULE_READY": allblue_contract_peer_schedule_write_ready(peer, First()); return;
            case "SCHEDULE_DISCONNECT": allblue_contract_peer_schedule_disconnect(peer, First()); return;
        }
        byte[] bytes = Fixture.Bytes(a[^1]);
        var n = (nuint)bytes.Length;
        switch (op)
        {
            case "PEER_PUSH_RX": allblue_contract_peer_push_rx(peer, bytes, n); break;
            case "PEER_PUSH_FLOW": allblue_contract_peer_push_flow(peer, bytes, n); break;
            case "PEER_SCHEDULE_RX": allblue_contract_peer_schedule_rx(peer, First(), bytes, n); break;
            case "PEER_SCHEDULE_FLOW": allblue_contract_peer_schedule_flow(peer, First(), bytes, n); break;
            case "PEER_FLOW_AFTER_TX": contract_flow_after_tx(peer, First(), bytes, n); break;
            case "PEER_INPUT": allblue_contract_hid_peer_push_input(peer, byte.Parse(a[0]), bytes, n); break;
            default: throw new InvalidOperationException($"Unknown operation {op}");
        }
    }

    internal void Packet(string op, string[] args)
    {
        byte[] buffer = new byte[4096];
        byte id = 0;
        nuint size;
        var status = op == "ASSERT_OUTPUT"
            ? allblue_contract_hid_peer_pop_output(peer, out id, buffer, (nuint)buffer.Length, out size)
            : allblue_contract_peer_pop_tx_packet(peer, buffer, (nuint)buffer.Length, out size);
        Fixture.Equal(status, op == "ASSERT_TX_EMPTY" ? -4 : 0);
        if (status != 0) return;
        if (op == "ASSERT_OUTPUT") Fixture.Equal(id, byte.Parse(args[0]));
        Fixture.Compare(buffer[..(int)size], args[^1]);
    }
    [DllImport(Lib)] static extern int allblue_contract_peer_open(nuint cap, int mode, nuint mtu, out nint peer, out nint handle);
    [DllImport(Lib)] static extern int contract_open_hid(int features, out nint peer, out nint handle);
    [DllImport("contract_profile")] static extern int contract_missing_ff03_mode();
    [DllImport(Lib)] static extern void contract_join(nint peer);
    [DllImport(Lib)] static extern void contract_free(nint peer);
    [DllImport(Lib)] static extern void allblue_contract_peer_push_rx(nint peer, byte[] b, nuint n);
    [DllImport(Lib)] static extern void allblue_contract_peer_push_flow(nint peer, byte[] b, nuint n);
    [DllImport(Lib)] static extern void contract_flow_after_tx(nint peer, int call, byte[] b, nuint n);
    [DllImport(Lib)] static extern void allblue_contract_peer_schedule_rx(nint peer, int ms, byte[] b, nuint n);
    [DllImport(Lib)] static extern void allblue_contract_peer_schedule_flow(nint peer, int ms, byte[] b, nuint n);
    [DllImport(Lib)] static extern void allblue_contract_peer_set_tx_rule(nint peer, int call, int status, nuint mtu);
    [DllImport(Lib)] static extern void allblue_contract_peer_set_write_ready(nint peer, int ready);
    [DllImport(Lib)] static extern void allblue_contract_peer_schedule_write_ready(nint peer, int ms);
    [DllImport(Lib)] static extern void allblue_contract_peer_schedule_disconnect(nint peer, int ms);
    [DllImport(Lib)] static extern void allblue_contract_hid_peer_push_input(nint peer, byte id, byte[] b, nuint n);
    [DllImport(Lib)] static extern int allblue_contract_hid_peer_pop_output(nint peer, out byte id, [Out] byte[] b, nuint cap, out nuint n);
    [DllImport(Lib)] static extern int allblue_contract_peer_pop_tx_packet(nint peer, [Out] byte[] b, nuint cap, out nuint n);
}
