using System.Diagnostics;
using System.Formats.Tar;
using System.IO.Compression;
using System.Runtime.InteropServices;
using System.Security.Cryptography;

namespace ALLBlue.Resolver;

internal static class NativeResolver
{
    internal const string Version = "0.2.11";
    private const string DefaultMirror = "https://github.com/fewensa/allblue/releases/download";
    private static readonly HttpClient Client = new(new SocketsHttpHandler { ConnectTimeout = TimeSpan.FromSeconds(10) });
    private static string? Env(string name) => Environment.GetEnvironmentVariable(name);

    internal static void Register(string library)
    {
        NativeLibrary.SetDllImportResolver(typeof(NativeResolver).Assembly, (name, _, _) =>
            name == library ? NativeLibrary.Load(Resolve(name, NativeHashes.Pins)) : 0);
    }

    internal static bool HasSymbol(string library, string symbol)
    {
        var handle = NativeLibrary.Load(Resolve(library, NativeHashes.Pins));
        try { return NativeLibrary.TryGetExport(handle, symbol, out _); }
        finally { NativeLibrary.Free(handle); }
    }

    internal static string Target()
    {
        var arch = RuntimeInformation.ProcessArchitecture;
        return (OperatingSystem.IsWindows(), OperatingSystem.IsMacOS(), OperatingSystem.IsLinux(), arch) switch
        {
            (true, _, _, Architecture.X64) => "windows-x86_64",
            (true, _, _, Architecture.X86) => "windows-i686",
            (true, _, _, Architecture.Arm64) => "windows-aarch64",
            (_, true, _, Architecture.X64 or Architecture.Arm64) => "macos-universal",
            (_, _, true, Architecture.X64) => "linux-x86_64-gnu",
            (_, _, true, Architecture.Arm64) => "linux-aarch64-gnu",
            (_, _, true, Architecture.Arm) => "linux-armv7-gnueabihf",
            _ => throw new PlatformNotSupportedException(RuntimeInformation.RuntimeIdentifier)
        };
    }

    internal static string Resolve(string library, IReadOnlyDictionary<string, string> pins)
    {
        bool windows = OperatingSystem.IsWindows();
        string file = windows ? library + ".dll" : "lib" + library + (OperatingSystem.IsMacOS() ? ".dylib" : ".so");
        string cargoFile = Path.GetFileNameWithoutExtension(file) + "_ffi" + Path.GetExtension(file);
        if (Env("ALLBLUE_LIB_DIR") is { Length: > 0 } dir)
        {
            foreach (string candidate in new[] { file, cargoFile })
            {
                string path = Path.GetFullPath(Path.Combine(dir, candidate));
                if (File.Exists(path)) return path;
            }
            throw new FileNotFoundException($"Missing {file} in ALLBLUE_LIB_DIR ({dir}).");
        }

        string package = library.Replace('_', '-');
        string target = Target();
        string home = Environment.GetFolderPath(Environment.SpecialFolder.UserProfile);
        string cache = Path.GetFullPath(Env("ALLBLUE_CACHE_DIR") ?? (windows
            ? Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "allblue", "cache")
            : Path.Combine(home, OperatingSystem.IsMacOS() ? "Library/Caches" : ".cache", "allblue")));
        if (Env("ALLBLUE_BUILD_FROM_SOURCE") == "1")
        {
            using var sourceLock = Acquire(cache, ".lock");
            return Build(cache, package, target, file, cargoFile);
        }
        // NuGet can stage RID assets next to the executable or in its runtimes tree.
        foreach (var path in new[] { Path.Combine(AppContext.BaseDirectory, file),
            Path.Combine(AppContext.BaseDirectory, "runtimes", RuntimeInformation.RuntimeIdentifier, "native", file) })
            if (File.Exists(path)) return path;

        string dest = Path.Combine(cache, "v" + Version, package, target);
        string member = (windows ? "bin/" : "lib/") + file;
        string primary = Path.Combine(dest, member);
        if (Verified(dest, primary)) return primary;
        using var cacheLock = Acquire(cache, $"v{Version}-{package}-{target}.lock");
        if (Verified(dest, primary)) return primary;
        if (Env("ALLBLUE_OFFLINE") == "1") throw new FileNotFoundException("No verified offline cache at " + dest);
        string asset = $"{package}-v{Version}-{target}" + (windows ? ".zip" : ".tar.gz");
        if (!pins.TryGetValue(asset, out var pin) || pin.Length != 64 || !pin.All(Uri.IsHexDigit))
            throw new InvalidDataException("Missing release SHA-256 for " + asset);

        string stage = Path.Combine(cache, "staging", Guid.NewGuid().ToString("N"));
        Directory.CreateDirectory(stage);
        try
        {
            string archive = Path.Combine(stage, asset);
            string url = (Env("ALLBLUE_MIRROR_URL") ?? DefaultMirror).TrimEnd('/') + $"/v{Version}/{asset}";
            Download(url, archive);
            if (!string.Equals(Digest(archive), pin, StringComparison.OrdinalIgnoreCase))
                throw new InvalidDataException("Checksum mismatch for " + asset);
            string extracted = Path.Combine(stage, "extracted");
            string output = Path.Combine(extracted, member);
            Directory.CreateDirectory(Path.GetDirectoryName(output)!);
            ExtractLibrary(archive, member, output);
            File.WriteAllText(Path.Combine(extracted, ".complete"), Digest(output) + "\n");
            Directory.CreateDirectory(Path.GetDirectoryName(dest)!);
            if (Directory.Exists(dest)) Directory.Delete(dest, recursive: true);
            Directory.Move(extracted, dest);
            return primary;
        }
        finally { Directory.Delete(stage, recursive: true); }
    }

    private static bool Verified(string dir, string primary)
    {
        try { return File.ReadAllText(Path.Combine(dir, ".complete")).Trim() == Digest(primary); }
        catch (IOException) { return false; }
    }

    private static string Digest(string path)
    {
        using var stream = File.OpenRead(path);
        return Convert.ToHexString(SHA256.HashData(stream)).ToLowerInvariant();
    }

    private static FileStream Acquire(string cache, string name)
    {
        Directory.CreateDirectory(cache);
        var timer = Stopwatch.StartNew();
        while (true)
        {
            try
            {
                var file = new FileStream(Path.Combine(cache, name), FileMode.OpenOrCreate,
                    FileAccess.ReadWrite, FileShare.None);
                try
                {
                    if (OperatingSystem.IsWindows()) file.Lock(0, 1);
                    return file;
                }
                catch { file.Dispose(); throw; }
            }
            catch (IOException) when (timer.Elapsed < TimeSpan.FromMinutes(5)) { Thread.Sleep(25); }
        }
    }

    private static string Build(string cache, string package, string host, string file, string cargoFile)
    {
        var dir = new DirectoryInfo(Env("ALLBLUE_SOURCE_DIR") ?? Environment.CurrentDirectory);
        while (dir != null && !File.Exists(Path.Combine(dir.FullName, "rust", "Cargo.toml"))) dir = dir.Parent;
        if (dir == null) throw new DirectoryNotFoundException("Set ALLBLUE_SOURCE_DIR to the ALLBlue checkout.");
        string target = Path.GetFullPath(Env("CARGO_TARGET_DIR") ?? Path.Combine(cache, "cargo"));
        var start = new ProcessStartInfo("cargo") { UseShellExecute = false, WorkingDirectory = dir.FullName };
        foreach (string arg in new[] { "build", "--offline", "--manifest-path", "rust/Cargo.toml",
            "-p", package + "-ffi", "--profile", "release-ffi", "--target-dir", target }) start.ArgumentList.Add(arg);
        start.Environment["CARGO_BUILD_JOBS"] = "4";
        using var process = Process.Start(start)!;
        process.WaitForExit();
        if (process.ExitCode != 0) throw new IOException("Native source build failed for " + package);
        string dirName = Path.Combine(cache, "from-source", Version, host);
        Directory.CreateDirectory(dirName);
        string dest = Path.Combine(dirName, file);
        string built = Path.Combine(target, "release-ffi", cargoFile);
        if (File.Exists(dest) && Digest(dest) == Digest(built)) return dest;
        string temporary = dest + "." + Guid.NewGuid().ToString("N");
        try
        {
            File.Copy(built, temporary);
            File.Move(temporary, dest, overwrite: true);
        }
        finally { File.Delete(temporary); }
        return dest;
    }

    private static void Download(string url, string archive)
    {
        for (int attempt = 0; ; attempt++)
        {
            try
            {
                using var timeout = new CancellationTokenSource(TimeSpan.FromSeconds(60));
                using var response = Client.GetAsync(url, HttpCompletionOption.ResponseHeadersRead, timeout.Token)
                    .GetAwaiter().GetResult();
                response.EnsureSuccessStatusCode();
                using var output = File.Create(archive);
                response.Content.CopyToAsync(output, timeout.Token).GetAwaiter().GetResult();
                return;
            }
            catch (HttpRequestException ex) when (attempt < 2 && (ex.StatusCode == null || (int)ex.StatusCode >= 500)) { }
            catch (TaskCanceledException) when (attempt < 2) { }
            Thread.Sleep(attempt == 0 ? 500 : 1500);
        }
    }

    // Materialize only the canonical regular library. Archive paths never become output paths.
    private static void ExtractLibrary(string archive, string member, string output)
    {
        using var input = File.OpenRead(archive);
        if (archive.EndsWith(".zip", StringComparison.Ordinal))
        {
            using var zip = new ZipArchive(input);
            var entry = zip.Entries.SingleOrDefault(e => e.FullName == member)
                ?? throw new InvalidDataException("Missing " + member);
            if ((entry.ExternalAttributes >> 16 & 0xf000) is not (0 or 0x8000))
                throw new InvalidDataException("Expected regular file " + member);
            entry.ExtractToFile(output);
            return;
        }
        using var gzip = new GZipStream(input, CompressionMode.Decompress);
        using var tar = new TarReader(gzip);
        while (tar.GetNextEntry() is { } entry)
        {
            if (entry.Name != member && entry.Name != "./" + member) continue;
            if (entry.EntryType is not (TarEntryType.RegularFile or TarEntryType.V7RegularFile))
                throw new InvalidDataException("Expected regular file " + member);
            using var result = new FileStream(output, FileMode.CreateNew);
            entry.DataStream?.CopyTo(result);
        }
        if (!File.Exists(output)) throw new InvalidDataException("Missing " + member);
    }
}
