namespace AllBlue;

// An async iterator cannot be disposed while MoveNextAsync is outstanding.
internal sealed class StateWatch(ALLBlueChannel channel, CancellationToken token)
    : IAsyncEnumerable<ConnectionState>
{
    public IAsyncEnumerator<ConnectionState> GetAsyncEnumerator(CancellationToken cancellationToken = default)
        => new Enumerator(channel, token, cancellationToken);

    private sealed class Enumerator : IAsyncEnumerator<ConnectionState>
    {
        private readonly object gate = new();
        private readonly CancellationTokenSource stop;
        private readonly IAsyncEnumerator<ConnectionState> inner;
        private Task<bool> pending = Task.FromResult(false);
        private Task? disposing;

        internal Enumerator(ALLBlueChannel channel, CancellationToken first, CancellationToken second)
        {
            stop = CancellationTokenSource.CreateLinkedTokenSource(first, second);
            inner = channel.StateChanges(stop.Token).GetAsyncEnumerator();
        }

        public ConnectionState Current => inner.Current;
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
