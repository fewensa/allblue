import { ErrorCode } from './Wire';

export class ALLBlueError extends Error {
  readonly status: number;
  constructor(status: number, message: string, name: string = "ALLBlueError") {
    super(message);
    this.status = status;
    this.name = name;
  }
}
export class InvalidArgumentError extends ALLBlueError {
  constructor(message: string) { super(-1, message, "InvalidArgumentError"); }
}
export class NotFoundError extends ALLBlueError {
  constructor(message: string) { super(-2, message, "NotFoundError"); }
}
export class PermissionError extends ALLBlueError {
  constructor(message: string) { super(-3, message, "PermissionError"); }
}
export class TimeoutError extends ALLBlueError {
  constructor(message: string) { super(-4, message, "TimeoutError"); }
}
export class DisconnectedError extends ALLBlueError {
  constructor(message: string) { super(-5, message, "DisconnectedError"); }
}
export class PacketTooBigError extends ALLBlueError {
  constructor(message: string) { super(-6, message, "PacketTooBigError"); }
}
export class UnsupportedError extends ALLBlueError {
  constructor(message: string) { super(-7, message, "UnsupportedError"); }
}
export class BusyError extends ALLBlueError {
  constructor(message: string) { super(-8, message, "BusyError"); }
}
export class IoError extends ALLBlueError {
  constructor(message: string) { super(-9, message, "IoError"); }
}
export class InternalError extends ALLBlueError {
  constructor(message: string) { super(-10, message, "InternalError"); }
}


export class CancelledError extends ALLBlueError {
  readonly code = ErrorCode.CANCELLED;
  constructor(message = "Operation cancelled") { super(ErrorCode.CANCELLED, message, "CancelledError"); }
}

export class ALLBlueHidError extends Error {
  readonly status: number;
  constructor(status: number, message: string, name: string = "ALLBlueHidError") {
    super(message);
    this.status = status;
    this.name = name;
  }
}

export class HidInvalidArgumentError extends ALLBlueHidError {
  constructor(message: string) {
    super(-1, message, "HidInvalidArgumentError");
  }
}
export class HidNotFoundError extends ALLBlueHidError {
  constructor(message: string) {
    super(-2, message, "HidNotFoundError");
  }
}
export class HidPermissionError extends ALLBlueHidError {
  constructor(message: string) {
    super(-3, message, "HidPermissionError");
  }
}
export class HidTimeoutError extends ALLBlueHidError {
  constructor(message: string) {
    super(-4, message, "HidTimeoutError");
  }
}
export class HidDisconnectedError extends ALLBlueHidError {
  constructor(message: string) {
    super(-5, message, "HidDisconnectedError");
  }
}
export class HidPacketTooBigError extends ALLBlueHidError {
  constructor(message: string) {
    super(-6, message, "HidPacketTooBigError");
  }
}
export class HidUnsupportedError extends ALLBlueHidError {
  constructor(message: string) {
    super(-7, message, "HidUnsupportedError");
  }
}
export class HidBusyError extends ALLBlueHidError {
  constructor(message: string) {
    super(-8, message, "HidBusyError");
  }
}
export class HidIoError extends ALLBlueHidError {
  constructor(message: string) {
    super(-9, message, "HidIoError");
  }
}
export class HidInternalError extends ALLBlueHidError {
  constructor(message: string) {
    super(-10, message, "HidInternalError");
  }
}

export function errorFromStatus(status: number, message: string): ALLBlueError {
  switch (status) {
    case -1: return new InvalidArgumentError(message);
    case -2: return new NotFoundError(message);
    case -3: return new PermissionError(message);
    case -4: return new TimeoutError(message);
    case -5: return new DisconnectedError(message);
    case -6: return new PacketTooBigError(message);
    case -7: return new UnsupportedError(message);
    case -8: return new BusyError(message);
    case -9: return new IoError(message);
    case -10: return new InternalError(message);
    case ErrorCode.CANCELLED: return new CancelledError(message);
    default: return new ALLBlueError(status, message);
  }
}

export function hidErrorFromStatus(status: number, message: string): ALLBlueHidError | CancelledError {
  switch (status) {
    case -1: return new HidInvalidArgumentError(message);
    case -2: return new HidNotFoundError(message);
    case -3: return new HidPermissionError(message);
    case -4: return new HidTimeoutError(message);
    case -5: return new HidDisconnectedError(message);
    case -6: return new HidPacketTooBigError(message);
    case -7: return new HidUnsupportedError(message);
    case -8: return new HidBusyError(message);
    case -9: return new HidIoError(message);
    case -10: return new HidInternalError(message);
    case ErrorCode.CANCELLED: return new CancelledError(message);
    default: return new ALLBlueHidError(status, message);
  }
}
