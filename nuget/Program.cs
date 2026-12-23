using System.ComponentModel;
using System.Diagnostics;
using System.Runtime.InteropServices;

const int Failure = 2;

var os = OperatingSystem.IsWindows() ? "win32" : OperatingSystem.IsMacOS() ? "darwin" : "linux";
var target = $"{os}-{RuntimeInformation.ProcessArchitecture.ToString().ToLowerInvariant()}";
var executable = OperatingSystem.IsWindows() ? "difr.exe" : "difr";
var program = Path.Combine(AppContext.BaseDirectory, "programs", target, executable);

if (!File.Exists(program))
{
    Console.Error.WriteLine($"difr: {target} is not supported");
    return Failure;
}

// Let difr decide how to handle Ctrl+C.
Console.CancelKeyPress += (_, e) => e.Cancel = true;

try
{
    // NuGet does not keep the executable bit when it unpacks files.
    if (!OperatingSystem.IsWindows())
    {
        var mode = File.GetUnixFileMode(program);
        if (!mode.HasFlag(UnixFileMode.UserExecute))
        {
            File.SetUnixFileMode(program, mode | UnixFileMode.UserExecute);
        }
    }

    using var process = Process.Start(new ProcessStartInfo(program, args) { UseShellExecute = false })!;
    process.WaitForExit();
    return process.ExitCode;
}
catch (Exception e) when (e is Win32Exception or IOException or UnauthorizedAccessException)
{
    Console.Error.WriteLine($"difr: {e.Message}");
    return Failure;
}
