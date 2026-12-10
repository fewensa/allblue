import type { BusinessError } from '@kit.BasicServicesKit';

export enum BridgeStatus {
  Ok = 0,
  InvalidArgument = -1,
  NotFound = -2,
  Permission = -3,
  Timeout = -4,
  Disconnected = -5,
  PacketTooBig = -6,
  Unsupported = -7,
  Busy = -8,
  Io = -9,
  Internal = -10,
  Cancelled = -11
}

export enum DisconnectKind {
  None = 0,
  LocalClose = 1,
  DeviceRemoved = 2,
  BluetoothLinkLost = 3,
  NetworkLost = 4,
  PeerClosed = 5,
  TransportError = 6,
  Unknown = 7
}

export enum AccessState {
  Ready = 0,
  PermissionNeeded = 1,
  SelectionNeeded = 2,
  PairingNeeded = 3,
  PoweredOff = 4,
  Denied = 5,
  Unsupported = 6,
  RequiresOperation = 7,
  Unknown = 8,
  Cancelled = 9,
  Timeout = 10,
  MissingConfiguration = 11,
  Unavailable = 12
}

export class BridgeError extends Error {
  readonly status: BridgeStatus;
  readonly platformCode: number;

  constructor(status: BridgeStatus, message: string, platformCode: number = 0) {
    super(message);
    this.status = status;
    this.platformCode = platformCode;
  }
}

export function mapKitError(error: Error, fallback: BridgeStatus = BridgeStatus.Io): BridgeError {
  if (error instanceof BridgeError) return error;
  const code = (error as BusinessError).code;
  let status = fallback;
  switch (code) {
    case 201:
    case 202:
    case 31400002:
    case 88080488:
    case 14400001:
      status = BridgeStatus.Permission;
      break;
    case 2501001:
    case 31400003:
      status = BridgeStatus.NotFound;
      break;
    case 401:
      status = BridgeStatus.InvalidArgument;
      break;
    case 801:
    case 2900004:
      status = BridgeStatus.Unsupported;
      break;
    case 31400004:
    case 88080486:
    case 14400007:
    case 2900006:
      status = BridgeStatus.Busy;
      break;
    case 14400008:
    case 2901054:
      status = BridgeStatus.Disconnected;
      break;
    case 31400006:
    case 14400011:
      status = BridgeStatus.Timeout;
      break;
  }
  return new BridgeError(status, error.message || 'HarmonyOS platform operation failed', code ?? 0);
}

export function transferLength(result: number, capacity: number): number {
  if (result < 0 || !Number.isInteger(result) || result > capacity) {
    throw new BridgeError(BridgeStatus.Io, 'Invalid transfer length from HarmonyOS');
  }
  return result;
}

export function closeQuietly(action: () => void): void {
  try {
    action();
  } catch (_error) {
    // Cleanup continues even if the device or platform service has already gone away.
  }
}

export function deadline<T>(task: Promise<T>, timeoutMs: number, description: string): Promise<T> {
  return new Promise<T>((resolve, reject) => {
    const timer = setTimeout(() => reject(new BridgeError(BridgeStatus.Timeout, description)), timeoutMs);
    task.then(
      (value: T) => { clearTimeout(timer); resolve(value); },
      (error: Error) => { clearTimeout(timer); reject(error); }
    );
  });
}
