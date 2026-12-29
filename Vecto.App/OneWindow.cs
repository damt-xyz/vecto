using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.Principal;

namespace Vecto.App;

/// <summary>
/// One running Vecto per user and desktop session. A second start hands its picture to the first one
/// over a named pipe and ends. When the first one does not answer, the second opens a window of its
/// own: two windows are better than none.
/// </summary>
sealed class OneWindow : IDisposable
{
    const int MaxPath = 32768;
    static readonly TimeSpan Patience = TimeSpan.FromSeconds(3);

    readonly string _name;
    readonly Mutex _mutex;
    readonly CancellationTokenSource _closing = new();

    /// <summary>The first one keeps the name; the others only knock.</summary>
    public bool IsFirst { get; }

    public OneWindow(string? name = null)
    {
        _name = name ?? DefaultName();
        _mutex = new Mutex(false, @"Local\" + _name, out bool created);
        IsFirst = created;
    }

    static string DefaultName()
    {
        using var user = WindowsIdentity.GetCurrent();
        using var me = Process.GetCurrentProcess();
        return $"damt.xyz.Vecto.{user.User?.Value}.{me.SessionId}";
    }

    /// <summary>Asks the first Vecto to come forward and to open a picture, if there is one. True when it did.</summary>
    public bool HandOver(string? picture)
    {
        try
        {
            using var pipe = new NamedPipeClientStream(".", _name, PipeDirection.InOut, PipeOptions.CurrentUserOnly | PipeOptions.Asynchronous);
            using var patience = new CancellationTokenSource(Patience);
            return Task.Run(async () =>
            {
                await pipe.ConnectAsync(patience.Token);
                // Windows lets only the program the user has just started come to the front, or whom it names
                if (GetNamedPipeServerProcessId(pipe.SafePipeHandle.DangerousGetHandle(), out uint first)) AllowSetForegroundWindow(first);
                using var writer = new BinaryWriter(pipe, System.Text.Encoding.UTF8, leaveOpen: true);
                writer.Write(picture == null ? "" : Path.GetFullPath(picture));
                writer.Flush();
                var answer = new byte[1];
                return await pipe.ReadAsync(answer, patience.Token) == 1 && answer[0] == 1;
            }).GetAwaiter().GetResult();
        }
        catch (Exception e) when (e is IOException or OperationCanceledException or TimeoutException or UnauthorizedAccessException)
        {
            return false;
        }
    }

    /// <summary>Waits for later starts. <paramref name="show"/> gets the picture, or null, on another thread, and says whether it could.</summary>
    public void Listen(Func<string?, bool> show) => _ = Task.Run(async () =>
    {
        while (!_closing.IsCancellationRequested)
        {
            try
            {
                using var pipe = new NamedPipeServerStream(_name, PipeDirection.InOut, 1, PipeTransmissionMode.Byte,
                    PipeOptions.CurrentUserOnly | PipeOptions.Asynchronous);
                await pipe.WaitForConnectionAsync(_closing.Token);
                // whoever connects and says nothing must not block the next one
                using var patience = CancellationTokenSource.CreateLinkedTokenSource(_closing.Token);
                patience.CancelAfter(Patience);
                using var hangUp = patience.Token.Register(pipe.Dispose);
                using var reader = new BinaryReader(pipe, System.Text.Encoding.UTF8, leaveOpen: true);
                var picture = reader.ReadString();
                if (picture.Length > MaxPath) continue;
                pipe.WriteByte((byte)(show(picture.Length == 0 ? null : picture) ? 1 : 0));
                pipe.WaitForPipeDrain();
            }
            catch (OperationCanceledException) { }
            catch (Exception e) when (e is IOException or ObjectDisposedException or InvalidOperationException or FormatException or UnauthorizedAccessException)
            {
                await Task.Delay(100);
            }
        }
    });

    public void Dispose()
    {
        _closing.Cancel();
        _mutex.Dispose();
    }

    [DllImport("kernel32.dll", SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    static extern bool GetNamedPipeServerProcessId(nint pipe, out uint processId);

    [DllImport("user32.dll")]
    [return: MarshalAs(UnmanagedType.Bool)]
    static extern bool AllowSetForegroundWindow(uint processId);
}
