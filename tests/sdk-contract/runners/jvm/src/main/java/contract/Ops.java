package contract;

import io.allblue.core.*;
import io.allblue.hid.*;
import java.time.Duration;
import java.util.function.Consumer;

/** Operations overridden by the coroutine facade for the Kotlin runner. */
public class Ops {
    protected ALLBlueChannel ch;
    protected ALLBlueHidDevice hid;
    public void attach(ALLBlueChannel ch) { this.ch = ch; }
    public void attach(ALLBlueHidDevice hid) { this.hid = hid; }
    public void write(byte[] b) { ch.writeAsync(b).join(); }
    public byte[] read(int n, int ms, boolean exact) {
        return exact ? ch.readExactAsync(n, Duration.ofMillis(ms)).join() : ch.readAsync(n, Duration.ofMillis(ms)).join();
    }
    public byte[] poll(int n) { return ch.tryRead(n); }
    public void clear() { ch.clearReadBuffer(); }
    public void flow(CustomFlowConfig config) { ch.setCustomFlow(config); }
    public void close() { ch.close(); }
    public AutoCloseable watch(Consumer<byte[]> sink) { return ch.watch(sink); }
    public AutoCloseable states(Consumer<ConnectionState> sink) { return ch.watchState(sink); }
    public void cancel(int ms) { throw new UnsupportedOperationException("No cancellable Java operation"); }
    public AutoCloseable reports(Consumer<HidInputReport> sink) { return hid.watchInputReports(sink); }
    public HidInputReport input(int cap, int ms) { return hid.readInputReport(cap, Duration.ofMillis(ms)); }
    public void output(byte id, byte[] b) { Runner.equal(hid.writeOutputReport(id, b), b.length); }
    public void send(byte id, byte[] b) { hid.sendFeatureReport(id, b); }
    public byte[] feature(byte id) { return hid.getFeatureReport(id, 4096); }
    public void clearHid() { hid.clearReadBuffer(); }
}
