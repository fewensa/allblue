package io.allblue.core;

import java.util.concurrent.CompletionStage;

/** Supplies one reply to a scoped Classic pairing challenge. Invoked on an SDK worker. */
@FunctionalInterface
public interface PairingHandler {
    CompletionStage<PairingReply> respond(PairingChallenge challenge);
}
