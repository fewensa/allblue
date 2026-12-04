package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.ClassicEndpoint;
import java.time.Duration;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.TimeUnit;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.BeforeEach;
import org.junit.jupiter.api.Test;
import static org.junit.jupiter.api.Assertions.*;
import static org.junit.jupiter.api.Assumptions.assumeTrue;

class ClassicPairingTest {
    private static final ClassicEndpoint TARGET = ClassicEndpoint.builder("00:11:22:33:44:55")
            .rfcommChannel(3).build();

    @BeforeEach void fixture() {
        assumeTrue("1".equals(System.getenv("ALLBLUE_PAIRING_FIXTURE")));
    }

    @Test void passiveReadinessNeverPromptsAndPairingUsesTheExactEndpoint() throws Exception {
        AtomicInteger challenges = new AtomicInteger();
        AccessRequest request = AccessRequest.pair(TARGET, prompt -> {
            challenges.incrementAndGet();
            assertEquals(PairingChallenge.Kind.CONFIRM, prompt.kind());
            assertEquals(TARGET.deviceId(), prompt.deviceId());
            assertEquals(Integer.valueOf(321456), prompt.passkey());
            return CompletableFuture.completedFuture(PairingReply.accept());
        });
        assertEquals(AccessStatus.PAIRING_NEEDED, ALLBlue.accessStatus(request).status());
        assertEquals(AccessStatus.PAIRING_NEEDED, ALLBlue.accessStatusAsync(request).get(2, TimeUnit.SECONDS).status());
        assertEquals(0, challenges.get());
        AccessResult ready = ALLBlue.requestAccess(request);
        assertEquals(AccessStatus.READY, ready.status());
        assertSame(TARGET, ready.endpoint());
        assertEquals(1, challenges.get());
    }

    @Test void refusalAndExplicitCancellationAreTypedOutcomes() {
        assertEquals(AccessStatus.DENIED, ALLBlue.requestAccess(AccessRequest.pair(TARGET,
                prompt -> CompletableFuture.completedFuture(PairingReply.reject()))).status());
        assertEquals(AccessStatus.CANCELLED, ALLBlue.requestAccess(AccessRequest.pair(TARGET,
                prompt -> CompletableFuture.completedFuture(PairingReply.cancel()))).status());
        assertThrows(IllegalStateException.class, () -> ALLBlue.requestAccess(AccessRequest.pair(TARGET,
                prompt -> { throw new IllegalStateException("handler failed"); })));
    }

    @Test void pinReplyIsScopedToThePeerThatRequestedIt() {
        ClassicEndpoint pinTarget = ClassicEndpoint.builder("00:11:22:33:44:66").build();
        AccessResult ready = ALLBlue.requestAccess(AccessRequest.pair(pinTarget, prompt -> {
            assertEquals(PairingChallenge.Kind.REQUEST_PIN, prompt.kind());
            assertEquals(pinTarget.deviceId(), prompt.deviceId());
            assertNull(prompt.passkey());
            return CompletableFuture.completedFuture(PairingReply.pin("1234"));
        }));
        assertEquals(AccessStatus.READY, ready.status());
        assertSame(pinTarget, ready.endpoint());
    }

    @Test void expiryAndFutureCancellationDiscardLateReplies() throws Exception {
        CompletableFuture<PairingReply> late = new CompletableFuture<>();
        CompletableFuture<PairingChallenge> seen = new CompletableFuture<>();
        AccessRequest timed = AccessRequest.pair(TARGET, prompt -> {
            seen.complete(prompt);
            return late;
        }, Duration.ofMillis(250));
        CompletableFuture<AccessResult> expiring = ALLBlue.requestAccessAsync(timed);
        assertEquals(TARGET.deviceId(), seen.get(2, TimeUnit.SECONDS).deviceId());
        assertEquals(AccessStatus.TIMEOUT, expiring.get(2, TimeUnit.SECONDS).status());
        late.complete(PairingReply.accept());

        CompletableFuture<PairingReply> afterCancel = new CompletableFuture<>();
        CompletableFuture<PairingChallenge> cancelPrompt = new CompletableFuture<>();
        CompletableFuture<AccessResult> cancelling = ALLBlue.requestAccessAsync(AccessRequest.pair(TARGET, prompt -> {
            cancelPrompt.complete(prompt);
            return afterCancel;
        }));
        cancelPrompt.get(2, TimeUnit.SECONDS);
        assertTrue(cancelling.cancel(false));
        afterCancel.complete(PairingReply.accept());
        assertTrue(cancelling.isCancelled());
        assertEquals(AccessStatus.READY, ALLBlue.requestAccess(AccessRequest.pair(TARGET,
                prompt -> CompletableFuture.completedFuture(PairingReply.accept()))).status());
    }
}
