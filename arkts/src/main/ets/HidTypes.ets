import { HidInvalidArgumentError, HidPacketTooBigError } from './Errors';
import { OpenRetry } from './Options';
import { AbortSignal } from './Cancellation';
import { WriteReport } from './ChannelTypes';
import { HidBusType } from './Wire';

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
export interface HidInputReport { readonly reportId: number; readonly data: Uint8Array }
export interface HidWriteReport extends WriteReport { readonly reportId: number }
export interface HidWriteReportOptions { onSubmitted?: () => void }
export type HidDeviceFilter = (info: ALLBlueHidInfo) => boolean;
export interface HidSignalOptions { signal?: AbortSignal }
export interface HidDiscoverOptions extends HidSignalOptions {
  interactive?: boolean;
  filter?: HidDeviceFilter;
  queueCapacity?: number;
}
export interface HidFilter { vendorId?: number; productId?: number; usagePage?: number; usage?: number }
export interface HidOpenOptions extends HidSignalOptions {
  interactive?: boolean;
  retry?: OpenRetry;
  filters?: readonly HidFilter[];
}
export interface HidReadOptions extends HidSignalOptions { timeoutMs?: number }
export interface HidWatchOptions extends HidSignalOptions { queueCapacity?: number }

export function validateReportId(reportId: number): number {
  if (!Number.isInteger(reportId) || reportId < 0 || reportId > 255) {
    throw new HidInvalidArgumentError('HID reportId must be in range 0..255, got ' + reportId);
  }
  return reportId;
}

export function hidLength(value: number, field: string): number {
  if (!Number.isSafeInteger(value) || value < 0) {
    throw new HidInvalidArgumentError(field + ' must be a non-negative integer');
  }
  return value;
}

export function normalizeFeatureReportPayload(reportId: number, rawBytes: Uint8Array, maxLength?: number): Uint8Array {
  validateReportId(reportId);
  const payload = reportId !== 0 && rawBytes[0] === reportId ? rawBytes.subarray(1) : rawBytes;
  if (maxLength !== undefined && payload.byteLength > hidLength(maxLength, 'maxLength')) {
    throw new HidPacketTooBigError('Feature report length ' + payload.byteLength + ' exceeds maxLength ' + maxLength);
  }
  return new Uint8Array(payload);
}

export function encodePrefixedHidReport(reportId: number, payload: Uint8Array): Uint8Array {
  validateReportId(reportId);
  if (reportId === 0) return new Uint8Array(payload);
  const frame = new Uint8Array(payload.byteLength + 1);
  frame[0] = reportId;
  frame.set(payload, 1);
  return frame;
}

export function decodeHidReportFrame(rawFrame: Uint8Array, usesReportIds: boolean): HidInputReport {
  if (!usesReportIds) return { reportId: 0, data: new Uint8Array(rawFrame) };
  if (rawFrame.length === 0) throw new HidInvalidArgumentError('Numbered HID report frame requires a leading report ID byte');
  return { reportId: rawFrame[0], data: new Uint8Array(rawFrame.subarray(1)) };
}
