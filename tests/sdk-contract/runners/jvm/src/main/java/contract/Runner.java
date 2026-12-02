package contract;

import io.allblue.core.*;
import io.allblue.hid.*;
import java.nio.file.*;
import java.util.*;
import java.util.concurrent.*;
import java.util.function.Consumer;

public final class Runner {
    static byte[] bytes(String s) {
        if (s.equals("-")) return new byte[0];
        byte[] b = new byte[s.length() / 2];
        for (int i = 0; i < b.length; i++) b[i] = (byte)Integer.parseInt(s.substring(2*i, 2*i+2), 16);
        return b;
    }
    static void equal(Object got, Object want) {
        if (!Objects.equals(got, want)) throw new AssertionError("Expected " + want + ", got " + got);
    }
    static void compare(byte[] got, String hex) { equal(Arrays.toString(got), Arrays.toString(bytes(hex))); }
    static int n(String s) { return Integer.parseInt(s); }

    static void status(Runnable action, int code, String variant) {
        try { action.run(); }
        catch (RuntimeException outer) {
            Throwable error = outer instanceof CompletionException ? outer.getCause() : outer;
            if (error instanceof ALLBlueException) {
                equal(((ALLBlueException)error).code(), code);
                if (variant != null) equal(error.getClass().getSimpleName(), variant.equals("InvalidArg") ? "InvalidArgument" : variant);
            } else if (error instanceof HidException) equal(((HidException)error).code(), code);
            else if (error instanceof IllegalStateException && "Device is closed".equals(error.getMessage())) equal(code, -5);
            else throw outer;
            equal(error.getMessage() != null && !error.getMessage().isEmpty(), true);
            return;
        }
        equal(code, 0);
    }
    static final class Watch<T> implements Consumer<T>, AutoCloseable {
        final BlockingQueue<T> items = new LinkedBlockingQueue<>();
        AutoCloseable subscription;
        public void accept(T value) { items.add(value); }
        T next() throws Exception {
            T item = items.poll(1, TimeUnit.SECONDS);
            if (item == null) throw new AssertionError("Subscription timeout");
            return item;
        }
        public void close() throws Exception { subscription.close(); }
    }
    final Peer peer = new Peer();
    final Ops ops;
    final Map<String, Watch<byte[]>> watches = new HashMap<>();
    final Watch<ConnectionState> states = new Watch<>();
    final Watch<HidInputReport> reports = new Watch<>();
    ALLBlueHidDevice hid;
    CompletableFuture<Void> closer;
    long elapsed;

    Runner(Ops ops) { this.ops = ops; }
    void execute(String op, String[] a) throws Exception {
        long start = System.nanoTime();
        switch (op) {
        case "OPEN_CHANNEL": case "OPEN_CHANNEL_WITHOUT_FF03":
            ops.attach(peer.channel(n(a[0]), n(a[1]), n(a[2]), op.endsWith("FF03"))); break;
        case "OPEN_HID": hid = peer.hid(n(a[0])); ops.attach(hid); break;
        case "WATCH_OPEN":
            Watch<byte[]> w = new Watch<>(); w.subscription = ops.watch(w); watches.put(a[0], w); break;
        case "WATCH_CLOSE": watches.remove(a[0]).close(); break;
        case "WATCH_STATE_OPEN": states.subscription = ops.states(states); break;
        case "ASSERT_DISCONNECTED_EVENT": while (states.next() != ConnectionState.DISCONNECTED) { } break;
        case "ASSERT_WATCH_NEXT": compare(watches.get(a[0]).next(), a[1]); break;
        case "CLEAR_READ_BUFFER": ops.clear(); break;
        case "ASSERT_READ": case "ASSERT_READ_EXACT":
            compare(ops.read(n(a[0]), n(a[1]), op.endsWith("EXACT")), a[2]); break;
        case "ASSERT_READ_STATUS": case "ASSERT_EXACT_STATUS":
            status(() -> ops.read(n(a[0]), n(a[1]), op.contains("EXACT")), n(a[2]), null); break;
        case "ASSERT_TRY_READ": compare(ops.poll(n(a[0])), a[1]); break;
        case "ASSERT_CANCEL_PENDING": ops.cancel(n(a[0])); break;
        case "ASSERT_WRITE": case "ASSERT_WRITE_ERROR":
            status(() -> ops.write(bytes(a[0])), n(a[a.length-1]), op.endsWith("ERROR") ? a[1] : null); break;
        case "ASSERT_NET_TRANSPORT":
            if (Transport.NET.code() != n(a[0])) throw new AssertionError("Net transport code");
            break;
        case "ASSERT_ELAPSED":
            if (elapsed < n(a[0]) || elapsed >= n(a[1])) throw new AssertionError("Elapsed " + elapsed + "ms");
            break;
        case "SET_CUSTOM_FLOW":
            ops.flow(new CustomFlowConfig(n(a[0]), n(a[1]), p -> new FlowDecision(p.length == 0 ? 0 : p[0] & 255,
                    p.length < 3 ? 0 : (p[1] & 255) | ((p[2] & 255) << 8)))); break;
        case "UNSET_CUSTOM_FLOW": ops.flow(null); break;
        case "SCHEDULE_CLOSE":
            closer = CompletableFuture.runAsync(() -> {
                try { Thread.sleep(n(a[0])); } catch (InterruptedException e) { throw new AssertionError(e); }
                ops.close();
            }); break;
        case "ASSERT_CLOSE": ops.close(); break;
        case "HID_OUTPUT": ops.output((byte)n(a[0]), bytes(a[1])); break;
        case "HID_SEND_FEATURE": ops.send((byte)n(a[0]), bytes(a[1])); break;
        case "ASSERT_INPUT": case "ASSERT_HID_WATCH":
            HidInputReport r = op.equals("ASSERT_INPUT") ? ops.input(n(a[0]), 1000) : reports.next();
            equal(r.reportId(), n(a[a.length-2])); compare(r.data(), a[a.length-1]); break;
        case "ASSERT_FEATURE": compare(ops.feature((byte)n(a[0])), a[1]); break;
        case "ASSERT_INPUT_STATUS": status(() -> ops.input(n(a[0]), n(a[1])), n(a[2]), null); break;
        case "ASSERT_FEATURE_STATUS": status(() -> ops.feature((byte)n(a[0])), n(a[1]), null); break;
        case "HID_WATCH": reports.subscription = ops.reports(reports); break;
        case "HID_CLEAR": ops.clearHid(); break;
        case "HID_CLOSE": hid.close(); break;
        default: peer.apply(op, a);
        }
        elapsed = TimeUnit.NANOSECONDS.toMillis(System.nanoTime() - start);
    }
    void finish() throws Exception {
        if (closer != null) closer.join();
        peer.apply("join");
        for (Watch<byte[]> w : watches.values()) w.close();
        if (states.subscription != null) states.close();
        if (reports.subscription != null) reports.close();
        if (hid != null) hid.close(); else ops.close();
        peer.apply("free");
    }
    public static void main(String[] args) throws Exception {
        Runner runner = null;
        String name = "";
        int assertions = 0;
        for (String line : Files.readAllLines(Paths.get(args[1]))) {
            String[] fields = line.split(" ");
            String op = fields[0];
            if (op.equals("CASE")) {
                equal(runner, null);
                runner = new Runner(args[0].equals("jvm-java") ? new Ops() :
                        (Ops)Class.forName("contract.KotlinOps").getDeclaredConstructor().newInstance());
                name = fields[1]; assertions = 0;
            } else if (op.equals("END_CASE")) {
                runner.finish(); runner = null;
                System.out.println("CONTRACT_PASS " + args[0] + " " + name + " " + assertions);
            } else {
                try { runner.execute(op, Arrays.copyOfRange(fields, 1, fields.length)); }
                catch (Throwable e) { throw new AssertionError(name + ": " + line, e); }
                if (op.startsWith("ASSERT_")) assertions++;
            }
        }
        equal(runner, null);
    }
}
