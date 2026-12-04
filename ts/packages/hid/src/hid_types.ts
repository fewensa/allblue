import { CancelledError, type OpenRetry, type WriteReport } from "@allbluex/core";

export type HidBusType = "unknown" | "usb" | "bluetooth" | "ble-hogp";

const BUS_TYPES: readonly HidBusType[] = ["unknown", "usb", "bluetooth", "ble-hogp"];

export function hidBusFromCode(code: number): HidBusType {
  return BUS_TYPES[code] ?? "unknown";
}

export interface ALLBlueHidInfo {
  readonly id: string;
  readonly path: string;
  readonly vid: number;
  readonly pid: number;
  readonly releaseNumber: number;
  readonly usagePage: number;
  readonly usage: number;
  readonly busType: HidBusType;
  readonly serialNumber: string | null;
  readonly manufacturer: string | null;
  readonly product: string | null;
  readonly maxInputReportLen: number;
  readonly maxOutputReportLen: number;
  readonly maxFeatureReportLen: number;
}

export interface HidInputReport {
  readonly reportId: number;
  readonly data: Uint8Array;
}
export interface HidWriteReport extends WriteReport { readonly reportId: number }
export interface HidWriteReportOptions { onSubmitted?: () => void }

export type HidDeviceFilter = (info: ALLBlueHidInfo) => boolean;

export interface HidSignalOptions {
  signal?: AbortSignal;
}

export interface HidDiscoverOptions extends HidSignalOptions {
  interactive?: boolean;
  filter?: HidDeviceFilter;
  queueCapacity?: number;
}

export interface HidOpenOptions extends HidSignalOptions {
  interactive?: boolean;
  retry?: OpenRetry;
  filters?: ReadonlyArray<{
    vendorId?: number;
    productId?: number;
    usagePage?: number;
    usage?: number;
  }>;
}

export interface HidReadOptions extends HidSignalOptions {
  timeoutMs?: number;
}

export interface HidWatchOptions extends HidSignalOptions {
  queueCapacity?: number;
}

export class ALLBlueHidError extends Error {
  constructor(
    readonly status: number,
    message: string,
  ) {
    super(message);
    this.name = new.target.name;
  }
}

export class HidInvalidArgumentError extends ALLBlueHidError {
  constructor(message: string) {
    super(-1, message);
  }
}
export class HidNotFoundError extends ALLBlueHidError {
  constructor(message: string) {
    super(-2, message);
  }
}
export class HidPermissionError extends ALLBlueHidError {
  constructor(message: string) {
    super(-3, message);
  }
}
export class HidTimeoutError extends ALLBlueHidError {
  constructor(message: string) {
    super(-4, message);
  }
}
export class HidDisconnectedError extends ALLBlueHidError {
  constructor(message: string) {
    super(-5, message);
  }
}
export class HidPacketTooBigError extends ALLBlueHidError {
  constructor(message: string) {
    super(-6, message);
  }
}
export class HidUnsupportedError extends ALLBlueHidError {
  constructor(message: string) {
    super(-7, message);
  }
}
export class HidBusyError extends ALLBlueHidError {
  constructor(message: string) {
    super(-8, message);
  }
}
export class HidIoError extends ALLBlueHidError {
  constructor(message: string) {
    super(-9, message);
  }
}
export class HidInternalError extends ALLBlueHidError {
  constructor(message: string) {
    super(-10, message);
  }
}

const HID_ERRORS = [
  HidInvalidArgumentError,
  HidNotFoundError,
  HidPermissionError,
  HidTimeoutError,
  HidDisconnectedError,
  HidPacketTooBigError,
  HidUnsupportedError,
  HidBusyError,
  HidIoError,
  HidInternalError,
  CancelledError,
];

export function hidErrorFromStatus(status: number, message: string): ALLBlueHidError {
  const ErrorType = HID_ERRORS[-status - 1];
  return ErrorType ? new ErrorType(message) : new ALLBlueHidError(status, message);
}

export function validateReportId(reportId: number): number {
  if (!Number.isInteger(reportId) || reportId < 0 || reportId > 0xff) {
    throw new HidInvalidArgumentError(`HID reportId must be in range 0..255, got ${reportId}`);
  }
  return reportId;
}

/**
 * Normalizes a WebHID receiveFeatureReport(reportId) buffer so numbered reports
 * (1..255) strip the leading report ID byte while unnumbered (0) reports return
 * payload bytes verbatim, matching liballblue_hid semantics identically.
 */
export function normalizeFeatureReportPayload(
  reportId: number,
  rawBytes: Uint8Array,
  maxLength?: number,
): Uint8Array {
  validateReportId(reportId);
  let payload = rawBytes;
  if (reportId !== 0 && payload.byteLength > 0 && payload[0] === reportId) {
    payload = payload.subarray(1);
  }
  if (maxLength !== undefined) {
    if (!Number.isSafeInteger(maxLength) || maxLength < 0) {
      throw new HidInvalidArgumentError("maxLength must be a non-negative integer");
    }
    if (payload.byteLength > maxLength) {
      throw new HidPacketTooBigError(
        `Feature report length ${payload.byteLength} exceeds maxLength ${maxLength}`,
      );
    }
  }
  const copy = new Uint8Array(payload.byteLength);
  copy.set(payload);
  return copy;
}

export function encodePrefixedHidReport(reportId: number, payload: Uint8Array): Uint8Array {
  validateReportId(reportId);
  if (reportId === 0) {
    const copy = new Uint8Array(payload.byteLength);
    copy.set(payload);
    return copy;
  }
  const framed = new Uint8Array(payload.byteLength + 1);
  framed[0] = reportId;
  framed.set(payload, 1);
  return framed;
}

export function decodeHidReportFrame(
  rawFrame: Uint8Array,
  usesReportIds: boolean,
): HidInputReport {
  if (!usesReportIds) {
    const copy = new Uint8Array(rawFrame.byteLength);
    copy.set(rawFrame);
    return { reportId: 0, data: copy };
  }
  if (rawFrame.byteLength === 0) {
    throw new HidInvalidArgumentError("Numbered HID report frame requires a leading report ID byte");
  }
  const copy = new Uint8Array(rawFrame.byteLength - 1);
  copy.set(rawFrame.subarray(1));
  return { reportId: rawFrame[0], data: copy };
}

export function normalizeDiscoverOptions(
  filterOrOptions?: HidDeviceFilter | HidDiscoverOptions,
): HidDiscoverOptions {
  if (typeof filterOrOptions === "function") {
    return { filter: filterOrOptions };
  }
  return filterOrOptions ?? {};
}
