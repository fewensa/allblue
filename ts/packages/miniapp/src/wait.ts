import { TimeoutError } from "@allbluex/core";

export function check(signal?: AbortSignal, deadline = Infinity) {
  if (signal?.aborted) throw signal.reason ?? Object.assign(new Error("Aborted"), { name: "AbortError" });
  if (Date.now() >= deadline) throw new TimeoutError("Mini-program operation timed out");
}

// Remove both the timer and the abort listener whichever event wins.
export function bounded<T>(start: () => Promise<T>, signal?: AbortSignal, deadline = Infinity): Promise<T> {
  return new Promise((resolve, reject) => {
    check(signal, deadline);
    let timer: ReturnType<typeof setTimeout>;
    function cleanup() {
      clearTimeout(timer);
      signal?.removeEventListener("abort", interrupted);
    }
    function interrupted() {
      cleanup();
      try { check(signal); } catch (error) { reject(error); return; }
      reject(new TimeoutError("Mini-program operation timed out"));
    }
    signal?.addEventListener("abort", interrupted);
    if (Number.isFinite(deadline)) timer = setTimeout(interrupted, deadline - Date.now());
    try { start().then(resolve, reject).then(cleanup); }
    catch (error) { cleanup(); reject(error); }
  });
}
export class Wakeup {
  private waits = new Set<() => void>();
  wake() {
    for (const resolve of this.waits) resolve();
    this.waits.clear();
  }
  async wait(signal?: AbortSignal, deadline?: number) {
    let resume: (() => void) | undefined;
    try {
      await bounded(() => new Promise<void>(resolve => {
        resume = resolve;
        this.waits.add(resolve);
      }), signal, deadline);
    } finally { if (resume) this.waits.delete(resume); }
  }
}
