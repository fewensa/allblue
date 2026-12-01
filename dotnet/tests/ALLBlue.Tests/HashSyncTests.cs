using System.Diagnostics;
using Xunit;

namespace AllBlue.Tests;

public class HashSyncTests
{
    [Fact]
    public void GeneratedCatalogsMatchReleaseSynchronizer()
    {
        var root = new DirectoryInfo(AppContext.BaseDirectory);
        while (root != null && !File.Exists(Path.Combine(root.FullName, "scripts", "sync-sdk-hashes.py"))) root = root.Parent;
        Assert.NotNull(root);
        var start = new ProcessStartInfo(OperatingSystem.IsWindows() ? "python" : "python3") { WorkingDirectory = root.FullName };
        start.ArgumentList.Add("dotnet/tests/ALLBlue.Tests/check_pins.py");
        using var process = Process.Start(start)!;
        process.WaitForExit();
        Assert.Equal(0, process.ExitCode);
    }
}
