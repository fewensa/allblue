import { createMiniAppALLBlue } from "@allbluex/miniapp";

const hex = data => Array.from(new Uint8Array(data), b => b.toString(16).padStart(2, "0")).join("");
function isUuid(value, short) {
  const id = value?.toLowerCase();
  return id === short || id === "0000" + short + "-0000-1000-8000-00805f9b34fb";
}

// Run in a bench MiniApp with a physically discovered device ID. Keep record() synchronous.
export async function runMiniAppIvt({ api, platform, deviceId, payload, record, beforeWrite,
  writeStallTimeoutMs = 3000, ivtFallbackOnCreditTimeout = false, preferredMtu }) {
  const clock = api.getPerformance?.() ?? Date;
  const start = clock.now();
  const log = (event, fields = {}) => record({ event, elapsedMs: clock.now() - start,
    utc: new Date().toISOString(), ...fields });
  let sequence = 0;
  function observeValue(e) {
    if (e.deviceId !== deviceId || !isUuid(e.serviceId, "ff00") || !isUuid(e.characteristicId, "ff03")) return;
    log("ff03", { hex: hex(e.value) });
  }
  function hostWrite(options) {
    const seq = ++sequence;
    const frame = { seq, characteristic: options.characteristicId, writeType: options.writeType,
      length: options.value.byteLength, hex: hex(options.value) };
    log("hostWriteSubmitted", frame);
    let completed = false;
    function settled(source, ok, result) {
      if (!completed) {
        completed = true;
        const message = result?.errMsg ?? result?.message;
        log("hostWriteSettled", { seq, source, ok, ...(message && { message }) });
      }
    }
    function success(source, result) {
      const ok = (!result?.errCode || Number(result.errCode) === 0) && (!result?.errMsg || /\bok\b/i.test(result.errMsg));
      settled(source, ok, result);
    }
    try {
      const result = api.writeBLECharacteristicValue({ ...options,
        success(value) { success("callback", value); options.success(value); },
        fail(error) { settled("callback", false, error); options.fail(error); },
      });
      if (typeof result?.then === "function") {
        result.then(value => success("promise", value), error => settled("promise", false, error));
      }
      return result;
    } catch (error) {
      settled("throw", false, error);
      throw error;
    }
  }
  const tracedApi = new Proxy({}, { get(_obj, key) {
    if (key === "writeBLECharacteristicValue") return hostWrite;
    const member = api[key];
    return typeof member === "function" ? member.bind(api) : member;
  } });
  const sdk = createMiniAppALLBlue({ api: tracedApi, platform });
  let channel;
  api.onBLECharacteristicValueChange(observeValue);
  try {
    log("openStarted", { platform, expectedBytes: payload.length, writeStallTimeoutMs, ivtFallbackOnCreditTimeout });
    channel = await sdk.open({ transport: "ble", deviceId, profile: "ivt-ff00", writeMode: "ivt-ff03",
      preferredMtu, writeStallTimeoutMs, ivtFallbackOnCreditTimeout });
    log("opened", { profile: await channel.profileInfo(), limits: await channel.mtu() });
    await beforeWrite?.();
    log("writeStarted");
    await channel.write(payload);
    log("writeReturned", { length: payload.length, limits: await channel.mtu() });
  } catch (error) {
    log("error", { name: error.name, message: error.message });
    throw error;
  } finally {
    try { await channel?.close(); } finally { api.offBLECharacteristicValueChange(observeValue); }
  }
}
