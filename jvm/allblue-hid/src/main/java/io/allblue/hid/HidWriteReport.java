package io.allblue.hid;

import java.nio.charset.StandardCharsets;

/** Progress for one discrete HID output report. Counts exclude the report ID and platform padding. */
public final class HidWriteReport {
    public enum Outcome { SUCCESS, FAILURE, CANCELLED }
    public enum Confirmation { DRIVER_ACCEPTED, OS_ACCEPTED }

    private final Outcome outcome;
    private final Confirmation confirmation;
    private final long confirmedBytes, unsubmittedBytes;
    private final Long submittedUnknownBytes;
    private final boolean observesSubmission;
    private final HidException error;

    private HidWriteReport(Outcome outcome, Confirmation confirmation, long confirmedBytes, Long submittedUnknownBytes,
                           long unsubmittedBytes, boolean observesSubmission, HidException error) {
        this.outcome = outcome;
        this.confirmation = confirmation;
        this.confirmedBytes = confirmedBytes;
        this.submittedUnknownBytes = submittedUnknownBytes;
        this.unsubmittedBytes = unsubmittedBytes;
        this.observesSubmission = observesSubmission;
        this.error = error;
    }
    static HidWriteReport fromNative(long[] fields, byte[] diagnostic) {
        HidException error = fields[2] == 0 ? null : new HidException((int)fields[2],
                diagnostic == null ? "HID output failed" : new String(diagnostic, StandardCharsets.UTF_8));
        return new HidWriteReport(Outcome.values()[(int)fields[0]], Confirmation.values()[(int)fields[1]],
                fields[3], fields[4] < 0 ? null : fields[4], fields[5], fields[6] != 0, error);
    }
    static HidWriteReport disconnected(int length) {
        return new HidWriteReport(Outcome.FAILURE, Confirmation.DRIVER_ACCEPTED, 0, 0L, length, false,
                new HidException(-5, "Device closed"));
    }
    public Outcome outcome() { return outcome; }
    public Confirmation confirmation() { return confirmation; }
    public long confirmedBytes() { return confirmedBytes; }
    /** Null when the backend cannot measure the count. */
    public Long submittedUnknownBytes() { return submittedUnknownBytes; }
    public long unsubmittedBytes() { return unsubmittedBytes; }
    public boolean observesSubmission() { return observesSubmission; }
    public HidException error() { return error; }
}
