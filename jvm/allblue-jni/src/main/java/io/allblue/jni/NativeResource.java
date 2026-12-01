package io.allblue.jni;

import java.lang.ref.Cleaner;
import java.lang.ref.Reference;
import java.util.*;
import java.util.concurrent.locks.ReentrantReadWriteLock;
import java.util.function.*;

/** Keeps a handle allocated while calls run. Native close wakes blocked I/O before free. */
public final class NativeResource implements AutoCloseable {
    private static final Cleaner CLEANER = Cleaner.create();
    private final State state;
    private final Cleaner.Cleanable cleanable;

    public NativeResource(long handle, LongConsumer close, LongConsumer free,
                          Function<NativeFailure, RuntimeException> errors) {
        if (handle == 0) throw new IllegalStateException("Missing native handle");
        this.state = new State(handle, close, free, errors);
        this.cleanable = CLEANER.register(this, state);
    }

    public <T> T use(LongFunction<T> op) {
        state.life.readLock().lock();
        try { return op.apply(state.open()); }
        catch (NativeFailure e) { throw state.errors.apply(e); }
        finally { state.life.readLock().unlock(); Reference.reachabilityFence(this); }
    }

    public void configure(LongConsumer op) {
        synchronized (state) {
            try { op.accept(state.open()); }
            catch (NativeFailure e) { throw state.errors.apply(e); }
            finally { Reference.reachabilityFence(this); }
        }
    }

    public Runnable watch(LongFunction<Long> register, BiConsumer<Long, Long> unwatch, Delivery<?> delivery) {
        synchronized (state) {
            long handle = state.open();
            try {
                long id = register.apply(handle);
                state.watches.put(id, new Watch(delivery, () -> unwatch.accept(handle, id)));
                return () -> cancel(id, delivery);
            } catch (NativeFailure e) { throw state.errors.apply(e); }
            finally { Reference.reachabilityFence(this); }
        }
    }

    private void cancel(long id, Delivery<?> delivery) {
        synchronized (state) {
            Watch watch = state.watches.get(id);
            if (watch != null && watch.delivery == delivery) {
                try { watch.unregister.run(); }
                catch (NativeFailure e) { throw state.errors.apply(e); }
                state.watches.remove(id);
            }
            delivery.stop();
        }
        delivery.drain();
    }

    @Override public void close() {
        state.run();
        cleanable.clean();
    }

    private static native void releaseDrainedWatch(long token);

    private static final class Watch {
        final Delivery<?> delivery;
        final Runnable unregister;
        Watch(Delivery<?> delivery, Runnable unregister) {
            this.delivery = delivery;
            this.unregister = unregister;
        }
    }

    private static final class State implements Runnable {
        final ReentrantReadWriteLock life = new ReentrantReadWriteLock();
        final Map<Long, Watch> watches = new HashMap<>();
        final LongConsumer close, free;
        final Function<NativeFailure, RuntimeException> errors;
        final long handle;
        volatile boolean closed;
        List<Watch> closing = List.of();

        State(long handle, LongConsumer close, LongConsumer free, Function<NativeFailure, RuntimeException> errors) {
            this.handle = handle;
            this.close = close;
            this.free = free;
            this.errors = errors;
        }
        long open() {
            if (closed) throw new IllegalStateException("Device is closed");
            return handle;
        }

        @Override public void run() {
            List<Watch> drains;
            synchronized (this) {
                if (!closed) {
                    closed = true;
                    closing = new ArrayList<>(watches.values());
                    try {
                        close.accept(handle);
                    } catch (NativeFailure e) {
                        throw errors.apply(e);
                    } finally {
                        // The native close has drained callback entry and woken readers.
                        // Let the final state event reach listeners before external close returns.
                        watches.forEach((id, watch) -> {
                            releaseDrainedWatch(id);
                            watch.delivery.finish();
                        });
                        watches.clear();
                        life.writeLock().lock();
                        try { free.accept(handle); }
                        finally { life.writeLock().unlock(); }
                    }
                }
                drains = closing;
            }
            for (Watch watch : drains) watch.delivery.drain();
            synchronized (this) {
                if (drains.stream().allMatch(watch -> watch.delivery.finished())) closing = List.of();
            }
        }
    }
}
