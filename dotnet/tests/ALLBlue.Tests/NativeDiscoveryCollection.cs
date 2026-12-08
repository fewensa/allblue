using Xunit;

namespace AllBlue.Tests;

// Native discovery activity is shared by every test in this process.
[CollectionDefinition(nameof(NativeDiscoveryCollection), DisableParallelization = true)]
public sealed class NativeDiscoveryCollection;
