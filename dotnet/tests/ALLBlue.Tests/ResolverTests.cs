using System.Formats.Tar;
using System.IO.Compression;
using System.Net;
using System.Net.Sockets;
using System.Security.Cryptography;
using System.Text;
using ALLBlue.Resolver;
using Xunit;

namespace AllBlue.Tests;

[CollectionDefinition("Resolver environment", DisableParallelization = true)]
public sealed class ResolverCollection;

[Collection("Resolver environment")]
public sealed class ResolverTests : IDisposable
{
    private readonly string cache = Directory.CreateTempSubdirectory("allblue-cache-").FullName;
    private readonly Dictionary<string, string?> original = [];
    private readonly string target = NativeResolver.Target();
    private readonly byte[] binary = [0, 3, 5, 255];
    private string Asset => $"allblue-v{NativeResolver.Version}-{target}" +
        (OperatingSystem.IsWindows() ? ".zip" : ".tar.gz");
    private static string Member => OperatingSystem.IsWindows() ? "bin/allblue.dll" :
        OperatingSystem.IsMacOS() ? "lib/liballblue.dylib" : "lib/liballblue.so";

    public ResolverTests()
    {
        Set("ALLBLUE_LIB_DIR", null);
        Set("ALLBLUE_BUILD_FROM_SOURCE", null);
        Set("ALLBLUE_CACHE_DIR", cache);
        Set("ALLBLUE_OFFLINE", null);
    }

    private void Set(string key, string? value)
    {
        original.TryAdd(key, Environment.GetEnvironmentVariable(key));
        Environment.SetEnvironmentVariable(key, value);
    }
    public void Dispose()
    {
        foreach (var pair in original) Environment.SetEnvironmentVariable(pair.Key, pair.Value);
        Directory.Delete(cache, true);
    }
    private string Resolve(string? pin = null) => NativeResolver.Resolve("allblue",
        pin == null ? new Dictionary<string, string>() : new Dictionary<string, string> { [Asset] = pin });

    private byte[] Archive()
    {
        using var buffer = new MemoryStream();
        if (OperatingSystem.IsWindows())
        {
            using var zip = new ZipArchive(buffer, ZipArchiveMode.Create, leaveOpen: true);
            using var entry = zip.CreateEntry(Member).Open();
            entry.Write(binary);
        }
        else
        {
            using var gzip = new GZipStream(buffer, CompressionMode.Compress, leaveOpen: true);
            using var tar = new TarWriter(gzip);
            using var input = new MemoryStream(binary);
            tar.WriteEntry(new PaxTarEntry(TarEntryType.RegularFile, Member) { DataStream = input });
        }
        return buffer.ToArray();
    }

    private async Task Serve(TcpListener server, byte[] archive, CancellationToken ct)
    {
        using var client = await server.AcceptTcpClientAsync(ct);
        using var stream = client.GetStream();
        using var reader = new StreamReader(stream, leaveOpen: true);
        Assert.StartsWith($"GET /mirror/v{NativeResolver.Version}/{Asset} ", await reader.ReadLineAsync(ct));
        while (await reader.ReadLineAsync(ct) is { Length: > 0 }) { }
        await stream.WriteAsync(Encoding.ASCII.GetBytes($"HTTP/1.1 200 OK\r\nContent-Length: {archive.Length}\r\nConnection: close\r\n\r\n"), ct);
        await stream.WriteAsync(archive, ct);
    }

    [Fact]
    public void MissingPinOfflineAndOverride()
    {
        Assert.Contains("Missing release SHA-256", Assert.Throws<InvalidDataException>(() => Resolve()).Message);
        Set("ALLBLUE_OFFLINE", "1");
        Assert.Throws<FileNotFoundException>(() => Resolve());
        Set("ALLBLUE_LIB_DIR", cache);
        Assert.Contains("ALLBLUE_LIB_DIR", Assert.Throws<FileNotFoundException>(() => Resolve()).Message);
        string local = Path.Combine(cache, Path.GetFileName(Member));
        File.WriteAllBytes(local, binary);
        Assert.Equal(local, Resolve());
    }

    [Theory]
    [InlineData(true)]
    [InlineData(false)]
    public async Task LockedDownloadVerifiesBeforePublishing(bool correct)
    {
        byte[] archive = Archive();
        string pin = correct ? Convert.ToHexString(SHA256.HashData(archive)).ToLowerInvariant() : new string('0', 64);
        using var server = new TcpListener(IPAddress.Loopback, 0);
        server.Start();
        Set("ALLBLUE_MIRROR_URL", $"http://127.0.0.1:{((IPEndPoint)server.LocalEndpoint).Port}/mirror");
        using var limit = new CancellationTokenSource(TimeSpan.FromSeconds(10));
        var request = Serve(server, archive, limit.Token);
        if (!correct)
        {
            var ex = await Assert.ThrowsAsync<InvalidDataException>(() => Task.Run(() => Resolve(pin)));
            Assert.Contains("Checksum mismatch", ex.Message);
            Assert.Empty(Directory.GetFiles(cache, ".complete", SearchOption.AllDirectories));
        }
        else
        {
            var results = await Task.WhenAll(Enumerable.Range(0, 4).Select(_ => Task.Run(() => Resolve(pin))))
                .WaitAsync(limit.Token);
            Assert.Single(results.Distinct());
            Assert.Equal(binary, File.ReadAllBytes(results[0]));
            Set("ALLBLUE_OFFLINE", "1");
            Assert.Equal(results[0], Resolve());
            File.WriteAllBytes(results[0], [1]);
            Assert.Throws<FileNotFoundException>(() => Resolve(pin));
        }
        await request;
        Assert.Empty(Directory.EnumerateFileSystemEntries(Path.Combine(cache, "staging")));
    }
}
