import type { WriteConfirmation, WriteReport } from "./channel.js";
import { abortError, CancelledError, DisconnectedError, InvalidArgumentError } from "./errors.js";

function interruption(signal: AbortSignal): Error {
  return signal.reason instanceof Error ? signal.reason : abortError(signal);
}

/** Serializes host writes and captures a cutoff before yielding to the host. */
export class SerialWrites {
  private tail: Promise<unknown> = Promise.resolve();
  private readonly tickets = new Set<AbortController>();

  run<T>(caller: AbortSignal | undefined, write: (signal: AbortSignal) => Promise<T>): Promise<T> {
    if (caller?.aborted) return Promise.reject(abortError(caller));
    const ticket = new AbortController();
    const cancelFromCaller = () => ticket.abort(abortError(caller!));
    caller?.addEventListener("abort", cancelFromCaller, { once: true });
    this.tickets.add(ticket);
    let active = false;
    const turn = this.tail.then(() => {
      active = true;
      if (ticket.signal.aborted) throw interruption(ticket.signal);
      return write(ticket.signal);
    });
    this.tail = turn.catch(() => {});
    return new Promise<T>((resolve, reject) => {
      const cancelQueued = () => {
        if (!active) {
          this.tickets.delete(ticket);
          reject(interruption(ticket.signal));
        }
      };
      ticket.signal.addEventListener("abort", cancelQueued, { once: true });
      void turn.then(resolve, reject).then(() => {
        this.tickets.delete(ticket);
        caller?.removeEventListener("abort", cancelFromCaller);
        ticket.signal.removeEventListener("abort", cancelQueued);
      });
    });
  }

  cancel(reason: Error = new CancelledError("Write cancelled")): void {
    for (const ticket of Array.from(this.tickets)) ticket.abort(reason);
  }
}

/** Retains the result of earlier packets when a later attempt fails. */
export class WriteProgress {
  private confirmed = 0;
  private attempted = 0;
  private observedAttempt = false;
  private notified = false;
  private callbackFailure?: { error: unknown };

  constructor(private readonly total: number, private confirmation: WriteConfirmation,
    private readonly observable: boolean, private readonly onSubmitted?: () => void) {}

  setConfirmation(confirmation: WriteConfirmation): void { this.confirmation = confirmation; }

  startPacket(length: number): void {
    this.attempted = length;
    this.observedAttempt = false;
  }

  submitted(): void {
    if (!this.observable) return;
    this.observedAttempt = true;
    if (this.notified || this.confirmed + this.attempted !== this.total) return;
    this.notified = true;
    try { this.onSubmitted?.(); } catch (error) { this.callbackFailure = { error }; }
  }

  completePacket(count = this.attempted, uncertain = false): void {
    if (!Number.isSafeInteger(count) || count < 0 || count > this.attempted) {
      throw new InvalidArgumentError("Invalid host write count");
    }
    this.confirmed += count;
    this.attempted = uncertain ? this.attempted - count : 0;
  }

  result(): WriteReport {
    if (this.callbackFailure) throw this.callbackFailure.error;
    return this.finish();
  }

  failure(error: unknown): WriteReport {
    if (this.callbackFailure) throw this.callbackFailure.error;
    if (error instanceof CancelledError && error.cause instanceof DisconnectedError) error = error.cause;
    return this.finish(error instanceof Error ? error : new Error(String(error)));
  }

  private finish(error?: Error): WriteReport {
    const cancelled = error instanceof CancelledError || error?.name === "AbortError";
    return {
      outcome: cancelled ? "cancelled" : error ? "failure" : "success",
      confirmation: this.confirmation,
      confirmedBytes: this.confirmed,
      submittedUnknownBytes: this.observedAttempt || !this.attempted ? this.attempted : null,
      unsubmittedBytes: this.total - this.confirmed - this.attempted,
      observesSubmission: this.observable,
      ...(error && { error }),
    };
  }
}
