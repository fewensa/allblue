namespace AllBlue;

// An async iterator cannot be disposed while MoveNextAsync is outstanding.
internal sealed class CancellableWatch<T>(Func<CancellationToken, IAsyncEnumerable<T>> watch, CancellationToken token)
    : IAsyncEnumerable<T>
{
    public IAsyncEnumerator<T> GetAsyncEnumerator(CancellationToken cancellationToken = default)
        => new Enumerator(watch, token, cancellationToken);

    private sealed class Enumerator : IAsyncEnumerator<T>
    {
        private readonly object gate = new();
        private readonly CancellationTokenSource stop;
        private readonly IAsyncEnumerator<T> inner;
        private Task<bool> pending = Task.FromResult(false);
        private Task? disposing;

        internal Enumerator(Func<CancellationToken, IAsyncEnumerable<T>> watch, CancellationToken first, CancellationToken second)
        {
            stop = CancellationTokenSource.CreateLinkedTokenSource(first, second);
            inner = watch(stop.Token).GetAsyncEnumerator();
        }

        public T Current => inner.Current;
        public ValueTask<bool> MoveNextAsync()
        {
            lock (gate)
            {
                if (disposing != null) return ValueTask.FromResult(false);
                if (!pending.IsCompleted) throw new InvalidOperationException("A state read is already pending.");
                pending = inner.MoveNextAsync().AsTask();
                return new(pending);
            }
        }

        public ValueTask DisposeAsync()
        {
            lock (gate) return new(disposing ??= FinishAsync());
        }

        private async Task FinishAsync()
        {
            try
            {
                stop.Cancel();
                try { await pending.ConfigureAwait(false); }
                catch (Exception) { /* The move's caller observes its exception. */ }
                await inner.DisposeAsync().ConfigureAwait(false);
            }
            finally { stop.Dispose(); }
        }
    }
}
