import { EventSink, Stop } from './Stream';

/** Bridge registration is asynchronous. A close racing registration still releases the handle. */
export function napiSubscription<T>(sink: EventSink<T>, start: () => Promise<number>,
  unsubscribe: (handle: number) => Promise<void>, mapError: (error: Error) => Error): Stop {
  let stopping: Promise<void> | undefined;
  const handle = Promise.resolve().then((): Promise<number | undefined> => {
    return sink.done ? Promise.resolve(undefined) : start();
  }).catch((error: Error): undefined => {
    sink.fail(mapError(error));
    return undefined;
  });
  return (): Promise<void> => {
    if (stopping === undefined) {
      stopping = handle.then((token: number | undefined): Promise<void> => {
        return token === undefined ? Promise.resolve() : unsubscribe(token);
      });
    }
    return stopping;
  };
}
