import { DisconnectKind, WriteConfirmation, WriteOutcome } from './Wire';

export interface DisconnectReason {
  readonly kind: DisconnectKind;
  readonly status?: number;
  readonly message?: string;
}
export interface WriteReport {
  readonly outcome: WriteOutcome;
  readonly confirmation: WriteConfirmation;
  readonly confirmedBytes: number;
  readonly submittedUnknownBytes: number | null;
  readonly unsubmittedBytes: number;
  readonly observesSubmission: boolean;
  readonly error?: Error;
}
export enum PacketKind {
  Data = 'data',
  FlowControl = 'flowControl',
}
export interface Packet {
  readonly kind?: PacketKind;
  readonly remoteIp?: string;
  readonly remotePort?: number;
  readonly source?: string;
  readonly data: Uint8Array;
  readonly serviceUuid?: string;
  readonly characteristicUuid?: string;
}
