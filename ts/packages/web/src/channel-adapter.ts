import { IoError, type DisconnectReason, type Packet, type WriteConfirmation, type WriteMode, type WriteOptions } from "@allbluex/core";

export interface WebTransportCallbacks {
  onData(bytes: Uint8Array, source?: Omit<Packet, "data">): void;
  onFlowControl(bytes: Uint8Array): void;
  onWriteReady(ready: boolean): void;
  onMaxPacketSize(size: number): void;
  onDisconnected(reason?: DisconnectReason): void;
  onReadError(error: Error): void;
}

export interface WebTransportAdapter {
  readonly writeTiming?: { interChunkDelayMs?: number; writeStallTimeoutMs?: number; ivtFallbackOnCreditTimeout?: boolean };
  readonly initialMaxPacketSize: number;
  readonly defaultWriteMode: WriteMode;
  readonly overrideChunkSize?: number | undefined;
  start(callbacks: WebTransportCallbacks): Promise<void>;
  readonly pullMode?: boolean;
  requestRead?(length: number, onEmpty?: () => void): void;
  readonly writeConfirmation?: WriteConfirmation;
  prepareWrite?(options: WriteOptions, signal: AbortSignal): Promise<WebPacketWriter>;
  sendPacket(slice: Uint8Array, lifetime?: AbortSignal, beforeSubmit?: AbortSignal): Promise<number | void>;
  close(): Promise<void>;
}

export interface WebPacketWriter {
  confirmation: WriteConfirmation;
  sendPacket(slice: Uint8Array, lifetime?: AbortSignal, beforeSubmit?: AbortSignal): Promise<number | void>;
}

export class PartialPacketWriteError extends IoError {
  constructor(message: string, readonly confirmedBytes: number) { super(message); }
}
