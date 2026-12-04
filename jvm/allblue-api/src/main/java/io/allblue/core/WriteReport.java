package io.allblue.core;

/** Final progress for one write at the backend's observed confirmation level. */
public final class WriteReport {
    public enum Outcome { SUCCESS, FAILURE, CANCELLED }
    public enum Confirmation { DRIVER_ACCEPTED, OS_ACCEPTED, PEER_ACKNOWLEDGED }

    private final Outcome outcome;
    private final Confirmation confirmation;
    private final long confirmedBytes, unsubmittedBytes;
    private final Long submittedUnknownBytes;
    private final boolean observesSubmission;
    private final ALLBlueException error;

    public WriteReport(Outcome outcome, Confirmation confirmation, long confirmedBytes, Long submittedUnknownBytes,
                       long unsubmittedBytes, boolean observesSubmission, ALLBlueException error) {
        this.outcome = outcome;
        this.confirmation = confirmation;
        this.confirmedBytes = confirmedBytes;
        this.submittedUnknownBytes = submittedUnknownBytes;
        this.unsubmittedBytes = unsubmittedBytes;
        this.observesSubmission = observesSubmission;
        this.error = error;
    }

    public Outcome outcome() { return outcome; }
    public Confirmation confirmation() { return confirmation; }
    public long confirmedBytes() { return confirmedBytes; }
    /** Null when the backend cannot measure this count. */
    public Long submittedUnknownBytes() { return submittedUnknownBytes; }
    public long unsubmittedBytes() { return unsubmittedBytes; }
    public boolean observesSubmission() { return observesSubmission; }
    public ALLBlueException error() { return error; }
}
