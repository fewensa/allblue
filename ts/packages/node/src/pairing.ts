import {
  CancelledError, InvalidArgumentError, NotFoundError, TimeoutError, throwIfAborted,
  type PairingChallenge, type PairingOptions,
} from "@allbluex/core";
import { nativeCall, Op, translate, type Binding, type RawPairingPrompt } from "./binding.js";

const decisions = { reject: 0, accept: 1, pin: 2, cancel: -11 } as const;

function challenge(prompt: RawPairingPrompt): PairingChallenge {
  const { kind, deviceId, displayPin, passkey } = prompt;
  if (kind === 1) return { kind: "requestPin", deviceId };
  if (kind === 2) return { kind: "confirm", deviceId, ...(passkey === undefined ? {} : { passkey }) };
  if (kind === 3 && displayPin !== undefined) return { kind: "displayPin", deviceId, pin: displayPin };
  throw new InvalidArgumentError("Unrecognized Classic pairing challenge");
}

export async function pairingAccess(api: Binding, args: object,
  { handler, timeoutMs = 30_000 }: PairingOptions, signal?: AbortSignal) {
  throwIfAborted(signal);
  const handle = await nativeCall(async () => api.pairingCreate(timeoutMs));
  const cancel = () => api.pairingCancel(handle);
  signal?.addEventListener("abort", cancel, { once: true });
  if (signal?.aborted) cancel();
  const task = nativeCall(() => api.run(Op.Access, null, { ...args, pairingDialog: handle }, 0));
  let finished = false;

  async function respond() {
    while (!finished) {
      let prompt;
      try { prompt = api.pairingTake(handle); }
      catch (error) {
        const cause = translate(error);
        if (cause instanceof TimeoutError || cause instanceof CancelledError) return task;
        throw cause;
      }
      if (!prompt) {
        await new Promise(resolve => setTimeout(resolve, 25));
        continue;
      }
      const reply = await handler!(challenge(prompt));
      if (!finished) {
        try {
          api.pairingReply(handle, prompt.ticket, decisions[reply.decision], reply.decision === "pin" ? reply.pin : undefined);
        } catch (error) {
          const cause = translate(error);
          if (cause instanceof TimeoutError || cause instanceof CancelledError || cause instanceof NotFoundError) return task;
          throw cause;
        }
      }
    }
    return task;
  }

  try {
    return await Promise.race([task, respond()]);
  } finally {
    finished = true;
    signal?.removeEventListener("abort", cancel);
    cancel();
    await task.catch(() => {});
    api.pairingClose(handle);
  }
}
