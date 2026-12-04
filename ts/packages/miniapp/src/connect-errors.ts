// Keep the public MiniApp error classes while distinguishing failed connect operations.
const failures = new WeakSet<Error>();
export function connectFailure<T extends Error>(error: T): T {
  failures.add(error);
  return error;
}
export function retryableConnect(error: unknown): boolean {
  return error instanceof Error && failures.has(error);
}
