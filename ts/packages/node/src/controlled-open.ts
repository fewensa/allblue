import { abortable, InvalidArgumentError, throwIfAborted, TimeoutError, UnsupportedError, type OpenOptions, type OpenRetry } from "@allbluex/core";
import { addon, nativeCall, Op, translate, type Handle } from "./binding.js";
import { NodeALLBlueChannel } from "./channel.js";
import { nativeEndpoint, type NativeEndpoint } from "./endpoint.js";

function validate(retry: OpenRetry) {
  for (const [value, minimum] of [[retry.maxAttempts, 1], [retry.delayMs, 0], [retry.timeoutMs, 1]] as const) {
    if (!Number.isSafeInteger(value) || value < minimum || value > 0xffffffff) {
      throw new InvalidArgumentError("Open retry exceeds the native unsigned 32-bit options");
    }
  }
}
async function loadWithin(load: () => Promise<void>, signal: AbortSignal | undefined, deadline: number) {
  let timer: ReturnType<typeof setTimeout>;
  const timeout = new Promise<never>((_, reject) => {
    const arm = () => {
      const ms = Math.ceil(deadline - performance.now());
      if (ms <= 0) reject(new TimeoutError("Open deadline expired during library resolution"));
      else timer = setTimeout(arm, Math.min(ms, 0x7fffffff));
    };
    arm();
  });
  try { await abortable(signal, () => Promise.race([load(), timeout])); }
  finally { clearTimeout(timer!); }
}
export async function controlledOpen(load: () => Promise<void>, endpoint: NativeEndpoint, options: OpenOptions = {},
  channel: (handle: Handle) => NodeALLBlueChannel) {
  const { signal, retry } = options;
  throwIfAborted(signal);
  let remaining = retry;
  if (retry) {
    validate(retry);
    const deadline = performance.now() + retry.timeoutMs;
    await loadWithin(load, signal, deadline);
    const timeoutMs = Math.ceil(deadline - performance.now());
    if (timeoutMs <= 0) throw new TimeoutError("Open deadline expired");
    remaining = { ...retry, timeoutMs };
  } else await abortable(signal, load);
  throwIfAborted(signal);
  const api = addon();
  const target = nativeEndpoint(endpoint);
  try {
    const token = api.openToken(remaining ?? null);
    if (!token) {
      if (retry || options.interactive) throw new UnsupportedError("Native library lacks controlled open");
      return await abortable(signal, async () => channel(await nativeCall(() => api.run(Op.Open, null, target, 0))),
        undefined, ch => ch.close());
    }
    const cancel = () => api.cancelOpen(token);
    signal?.addEventListener("abort", cancel, { once: true });
    try {
      throwIfAborted(signal);
      const raw = await api.run(Op.Open, null, { ...target, openControl: token, interactive: !!options.interactive }, 0);
      const ch = channel(raw);
      if (signal?.aborted) { await ch.close(); throwIfAborted(signal); }
      return ch;
    } finally { signal?.removeEventListener("abort", cancel); }
  } catch (error) {
    throwIfAborted(signal);
    throw translate(error);
  }
}
