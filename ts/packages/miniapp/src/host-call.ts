import { ALLBlueError, CancelledError, BusyError, DisconnectedError, InvalidArgumentError, IoError, NotFoundError, PermissionError,
  TimeoutError, UnsupportedError } from "@allbluex/core";

export class PermissionDeniedError extends PermissionError {}
export class DeviceUnavailableError extends NotFoundError {}

// Only these native socket reasons classify a completed TCP connect operation.
export class SocketRefusedError extends DeviceUnavailableError {}
export class SocketTimedOutError extends TimeoutError {}

export function netError(error: unknown): ALLBlueError {
  if (error instanceof ALLBlueError) return error;
  const info = error as { errCode?: number; errno?: number; errMsg?: string; message?: string } | null;
  const message = info?.errMsg ?? info?.message ?? String(error);
  const code = Number(info?.errCode ?? info?.errno);
  if (code === 12001 || /not support|unsupported|not available on ios/i.test(message)) {
    return new UnsupportedError(message);
  }
  if (/(?:^|:)fail cancel(?:led)?$/i.test(message)) return new CancelledError(message);
  if (code === 12004) return new BusyError(message);
  if (code === 12008) return new InvalidArgumentError(message);
  if ([12002, 12006, 12007, 12009, 12011, 12014].includes(code) || /permission|denied|auth deny|eacces|eperm|operation not permitted/i.test(message)) {
    return new PermissionDeniedError(message);
  }
  if ([61, 111, 10061].includes(code) || /ECONNREFUSED|connection refused/i.test(message)) return new SocketRefusedError(message);
  if ([60, 110, 10060].includes(code) || /ETIMEDOUT/i.test(message)) return new SocketTimedOutError(message);
  if (code === 12003 || /timed?\s*out/i.test(message)) return new TimeoutError(message);
  if ([12000, 12005, 12013, 61, 111, 10061].includes(code) || /unreachable|refused|not found|wifi.*disabled/i.test(message)) {
    return new DeviceUnavailableError(message);
  }
  if ([32, 54, 104, 107, 10054, 10057].includes(code) || /disconnect|closed|reset|not connected|broken pipe/i.test(message)) return new DisconnectedError(message);
  return new IoError(message);
}

export function invoke<T extends { errMsg?: string }>(
  start: (success: (result: T) => void, fail: (error: unknown) => void) => unknown,
  translate: (error: unknown) => Error,
): Promise<T> {
  return new Promise((resolve, reject) => {
    let settled = false;
    function fail(error: unknown) {
      if (settled) return;
      settled = true;
      reject(translate(error));
    }
    function success(value: T) {
      if (settled) return;
      if ((value && "errCode" in value && Number(value.errCode) !== 0) ||
          (value?.errMsg && !/\bok\b/i.test(value.errMsg))) return fail(value);
      settled = true;
      resolve(value);
    }
    try {
      const result = start(success, fail) as PromiseLike<T> | undefined;
      if (typeof result?.then === "function") result.then(success, fail);
    } catch (error) { fail(error); }
  });
}
