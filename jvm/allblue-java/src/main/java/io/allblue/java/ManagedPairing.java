package io.allblue.java;

import io.allblue.core.*;
import io.allblue.jni.CoreNative;
import io.allblue.jni.PairingRecord;
import java.nio.charset.StandardCharsets;
import java.util.Objects;
import java.util.concurrent.CompletableFuture;

/** Owns one native pairing transaction and delivers its prompts off the native worker. */
final class ManagedPairing {
    private final CompletableFuture<AccessResult> result = new CompletableFuture<>();
    private long dialog;
    private Throwable handlerFailure;

    private ManagedPairing(long dialog) {
        this.dialog = dialog;
        result.whenComplete((value, error) -> cancel());
    }

    static CompletableFuture<AccessResult> submit(AccessRequest request) {
        final ManagedPairing operation;
        try {
            long timeout = Desktop.millis(request.pairingTimeout());
            if (timeout == 0) throw new IllegalArgumentException("Pairing timeout must be at least one millisecond");
            operation = new ManagedPairing(Desktop.call(() -> CoreNative.pairingCreate(timeout)));
        } catch (ALLBlueException.Unsupported failure) {
            return CompletableFuture.completedFuture(new AccessResult(AccessStatus.UNSUPPORTED, null));
        }
        try {
            Desktop.IO.execute(() -> operation.run(request));
        } catch (RuntimeException failure) {
            operation.close();
            throw failure;
        }
        try {
            Desktop.IO.execute(() -> operation.poll(request.pairingHandler()));
        } catch (RuntimeException failure) {
            operation.fail(failure);
        }
        return operation.result;
    }

    private void run(AccessRequest request) {
        AccessResult value = null;
        Throwable failure = null;
        try {
            value = AccessOperation.evaluate(request, true, 0, dialog);
        } catch (Throwable error) {
            failure = error;
        }
        Throwable callbackError = close();
        if (callbackError != null && (value == null || value.status() == AccessStatus.CANCELLED))
            failure = callbackError;
        if (failure == null) result.complete(value);
        else result.completeExceptionally(failure);
    }

    private void poll(PairingHandler handler) {
        try {
            while (true) {
                PairingRecord prompt;
                synchronized (this) {
                    if (dialog == 0 || result.isDone() || handlerFailure != null) return;
                    prompt = Desktop.call(() -> CoreNative.pairingTake(dialog));
                }
                if (prompt == null) {
                    Thread.sleep(10);
                    continue;
                }
                if (result.isDone()) return;
                handler.respond(challenge(prompt)).whenComplete((reply, failure) -> {
                    if (failure != null) fail(failure);
                    else reply(prompt.ticket, reply);
                });
            }
        } catch (ALLBlueException.Timeout | ALLBlueException.Cancelled terminal) {
            // The Access call returns the terminal status after the host has settled.
        } catch (InterruptedException interrupted) {
            Thread.currentThread().interrupt();
            fail(interrupted);
        } catch (Throwable failure) {
            fail(failure);
        }
    }

    private static PairingChallenge challenge(PairingRecord prompt) {
        PairingChallenge.Kind kind;
        switch (prompt.kind) {
            case 1: kind = PairingChallenge.Kind.REQUEST_PIN; break;
            case 2: kind = PairingChallenge.Kind.CONFIRM; break;
            case 3: kind = PairingChallenge.Kind.DISPLAY_PIN; break;
            default: throw new ALLBlueException.Internal("Unexpected Classic pairing challenge");
        }
        return new PairingChallenge(kind, new String(prompt.peer, StandardCharsets.UTF_8),
                prompt.passkey < 0 ? null : prompt.passkey,
                prompt.display == null ? null : new String(prompt.display, StandardCharsets.UTF_8));
    }

    private synchronized void reply(long ticket, PairingReply reply) {
        if (dialog == 0 || result.isDone() || handlerFailure != null) return;
        try {
            PairingReply answer = Objects.requireNonNull(reply, "Pairing handler returned no reply");
            Desktop.call(() -> {
                CoreNative.pairingReply(dialog, ticket, answer.decision().code(),
                        answer.pin() == null ? null : answer.pin().getBytes(StandardCharsets.UTF_8));
                return null;
            });
        } catch (ALLBlueException.NotFound | ALLBlueException.Timeout | ALLBlueException.Cancelled stale) {
            // The host can settle the prompt while application code is responding.
        } catch (Throwable failure) {
            fail(failure);
        }
    }

    private synchronized void fail(Throwable failure) {
        if (dialog == 0 || result.isDone() || handlerFailure != null) return;
        handlerFailure = failure;
        cancel();
    }

    private synchronized void cancel() {
        if (dialog != 0) CoreNative.pairingCancel(dialog);
    }

    private synchronized Throwable close() {
        CoreNative.pairingFree(dialog);
        dialog = 0;
        return handlerFailure;
    }
}
