import { ClassicEndpoint, Endpoint } from './Options';
import { AccessOperation, AccessStatus, Transport } from './Wire';

export interface PairingChallenge {
  kind: PairingChallengeKind;
  deviceId: string;
  passkey?: number;
  pin?: string;
}
export interface PairingReply {
  decision: PairingDecision;
  pin?: string;
}
export interface PairingOptions {
  handler?: (challenge: PairingChallenge) => PairingReply | Promise<PairingReply>;
  timeoutMs?: number;
}
export interface AccessResult {
  readonly status: AccessStatus;
  readonly endpoint?: Endpoint;
  readonly message?: string;
}
export class AccessRequest {
  readonly operation: AccessOperation;
  readonly transport?: Transport;
  readonly endpoint?: Endpoint;
  readonly handler?: (challenge: PairingChallenge) => PairingReply | Promise<PairingReply>;
  readonly timeoutMs?: number;

  constructor(operation: AccessOperation, transport?: Transport, endpoint?: Endpoint, pairing?: PairingOptions) {
    this.operation = operation;
    this.transport = transport;
    this.endpoint = endpoint;
    this.handler = pairing?.handler;
    this.timeoutMs = pairing?.timeoutMs;
  }

  static discover(transport: Transport): AccessRequest { return new AccessRequest(AccessOperation.Discover, transport); }
  static localNetwork(): AccessRequest { return new AccessRequest(AccessOperation.LocalNetwork); }
  static open(endpoint: Endpoint): AccessRequest { return new AccessRequest(AccessOperation.Open, undefined, endpoint); }
  static select(endpoint: Endpoint): AccessRequest { return new AccessRequest(AccessOperation.Select, undefined, endpoint); }
  static pair(endpoint: ClassicEndpoint, options?: PairingOptions): AccessRequest {
    return new AccessRequest(AccessOperation.Pair, undefined, endpoint, options);
  }
}

export enum PairingChallengeKind {
  RequestPin = 'requestPin',
  Confirm = 'confirm',
  DisplayPin = 'displayPin',
}

export enum PairingDecision {
  Accept = 'accept',
  Reject = 'reject',
  Cancel = 'cancel',
  Pin = 'pin',
}
