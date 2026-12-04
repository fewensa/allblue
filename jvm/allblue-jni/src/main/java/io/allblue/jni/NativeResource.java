package io.allblue.jni;

import java.util.*;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.Executor;
import java.util.concurrent.locks.ReentrantReadWriteLock;
import java.util.function.*;

/** Keeps a handle allocated while calls run. Native close wakes blocked I/O before free. */
public final class NativeResource implements AutoCloseable {
    private volatile boolean reachable;
    private final State state;
    private final ResourceCleanup cleanable;

    public NativeResource(long handle, LongConsumer close, LongConsumer free,
                          Function<NativeFailure, RuntimeException> errors) {
        if (handle == 0) throw new IllegalStateException("Missing native handle");
        this.state = new State(handle, close, free, errors);
        this.cleanable = new ResourceCleanup(this, state);
    }

    public <T> T use(LongFunction<T> op) {
        state.life.readLock().lock();
        try { return op.apply(state.open()); }
        catch (NativeFailure e) { throw state.errors.apply(e); }
        finally { state.life.readLock().unlock(); reachable = true; }
    }

    /** Transfers a single-use resource to a scheduled operation, including cleanup on rejection. */
    public <T> CompletableFuture<T> submitAndClose(Executor executor, LongFunction<T> op) {
        CompletableFuture<T> result = new CompletableFuture<>();
        try {
            executor.execute(() -> {
                try { if (!result.isCancelled()) result.complete(use(op)); }
                catch (Throwable failure) { result.completeExceptionally(failure); }
                finally { close(); }
            });
        } catch (RuntimeException | Error rejected) {
            close();
            throw rejected;
        }
        return result;
    }

    /** A terminal getter may inspect the handle during close, or a retained snapshot after free. */
    public <T> T inspect(LongFunction<T> op, Supplier<T> afterFree) {
        state.life.readLock().lock();
        try { return state.freed ? afterFree.get() : op.apply(state.handle); }
        catch (NativeFailure e) { throw state.errors.apply(e); }
        finally { state.life.readLock().unlock(); reachable = true; }
    }

    public void configure(LongConsumer op) {
        synchronized (state) {
            try { op.accept(state.open()); }
            catch (NativeFailure e) { throw state.errors.apply(e); }
            finally { reachable = true; }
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
            finally { reachable = true; }
        }
    }

    private void cancel(long id, Delivery<?> delivery) {
        synchronized (state) {
            Watch watch = state.watches.get(id);
            if (watch != null && watch.delivery == delivery) {
                try {
                    watch.unregister.run();
                    state.watches.remove(id);
                } catch (NativeFailure e) {
                    // Remote disconnect may already have removed the watcher. Keep
                    // its JNI token until close has drained any last callback.
                    if (e.code != -2) throw state.errors.apply(e);
                }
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
        boolean freed;
        List<Watch> closing = Collections.emptyList();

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
                        try { freed = true; free.accept(handle); }
                        finally { life.writeLock().unlock(); }
                    }
                }
                drains = closing;
            }
            for (Watch watch : drains) watch.delivery.drain();
            synchronized (this) {
                if (drains.stream().allMatch(watch -> watch.delivery.finished())) closing = Collections.emptyList();
            }
        }
    }
}
