export class ALLBlueError extends Error {
  constructor(readonly status: number, message: string) {
    super(message);
    this.name = new.target.name;
  }
}
export class InvalidArgumentError extends ALLBlueError {
  constructor(message: string) { super(-1, message); }
}
export class NotFoundError extends ALLBlueError {
  constructor(message: string) { super(-2, message); }
}
export class PermissionError extends ALLBlueError {
  constructor(message: string) { super(-3, message); }
}
export class TimeoutError extends ALLBlueError {
  constructor(message: string) { super(-4, message); }
}
export class DisconnectedError extends ALLBlueError {
  constructor(message: string) { super(-5, message); }
}
export class PacketTooBigError extends ALLBlueError {
  constructor(message: string) { super(-6, message); }
}
export class UnsupportedError extends ALLBlueError {
  constructor(message: string) { super(-7, message); }
}
export class BusyError extends ALLBlueError {
  constructor(message: string) { super(-8, message); }
}
export class IoError extends ALLBlueError {
  constructor(message: string) { super(-9, message); }
}
export class InternalError extends ALLBlueError {
  constructor(message: string) { super(-10, message); }
}
const errors = [InvalidArgumentError, NotFoundError, PermissionError, TimeoutError,
  DisconnectedError, PacketTooBigError, UnsupportedError, BusyError, IoError, InternalError];
export function errorFromStatus(status: number, message: string): ALLBlueError {
  const ErrorType = errors[-status - 1];
  return ErrorType ? new ErrorType(message) : new ALLBlueError(status, message);
}
