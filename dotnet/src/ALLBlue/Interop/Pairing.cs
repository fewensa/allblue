using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using AllBlue.Exceptions;
using Microsoft.Win32.SafeHandles;

namespace AllBlue.Interop;

[StructLayout(LayoutKind.Sequential)]
internal struct NativePairingPrompt
{
    internal ulong Ticket;
    internal PairingKind Kind;
    internal int Passkey;
    internal nint DeviceId, DisplayPin;
}

internal sealed class PairingDialogHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    internal PairingDialogHandle(uint timeoutMs) : base(true)
    {
        Errors.Check(Native.NewPairingDialog(timeoutMs, out var raw));
        SetHandle(raw);
    }

    internal void Cancel() => Native.CancelPairingDialog(this);

    protected override bool ReleaseHandle()
    {
        Native.FreePairingDialog(handle);
        return true;
    }

    internal unsafe (ulong, PairingPrompt)? Take()
    {
        Errors.Check(Native.TakePairingPrompt(this, out var raw));
        if (raw == null) return null;
        try
        {
            string? id = Marshal.PtrToStringUTF8(raw->DeviceId);
            string? display = Marshal.PtrToStringUTF8(raw->DisplayPin);
            if (string.IsNullOrEmpty(id) || !Enum.IsDefined(raw->Kind) ||
                (raw->Kind == PairingKind.DisplayPin && string.IsNullOrEmpty(display)))
                throw new InvalidDataException("Invalid Classic pairing challenge.");
            uint? passkey = raw->Passkey >= 0 ? (uint)raw->Passkey : null;
            return (raw->Ticket, new(raw->Kind, id, passkey, display));
        }
        finally { Native.FreePairingPrompt(raw); }
    }

    internal void Reply(ulong ticket, PairingKind kind, PairingReply reply)
    {
        if (reply.Decision == 2)
        {
            if (kind != PairingKind.RequestPin || reply.PinValue is not { } pin ||
                pin.Contains('\0') || Encoding.UTF8.GetByteCount(pin) is < 1 or > 255)
                throw new ArgumentException("Expected a pairing PIN of 1–255 UTF-8 bytes.");
        }
        else if (reply.Decision == 1 && kind == PairingKind.RequestPin)
            throw new ArgumentException("This prompt requires a PIN.");
        Errors.Check(Native.ReplyPairingPrompt(this, ticket, reply.Decision, reply.PinValue));
    }
}

internal static class PairingInterop
{
    internal static async Task<AccessResult> RunAsync(AccessRequest request, PairingHandler handler,
        TimeSpan? timeout, CancellationToken ct)
    {
        if (ct.IsCancellationRequested) return new(AccessStatus.Cancelled);
        var duration = timeout ?? TimeSpan.FromSeconds(30);
        if (duration <= TimeSpan.Zero) throw new ArgumentOutOfRangeException(nameof(timeout));
        using var dialog = new PairingDialogHandle(OpenChannel.TimeoutMs(duration));
        using var cancellation = ct.Register(dialog.Cancel);
        var handlerCancellation = new CancellationTokenSource();
        var worker = Task.Run(() => AccessInterop.EvaluatePairing(request, dialog));
        var accepted = false;
        try
        {
            await Pump(dialog, handler, handlerCancellation.Token, ct, worker).ConfigureAwait(false);
            var outcome = await worker.ConfigureAwait(false);
            if (ct.IsCancellationRequested) return new(AccessStatus.Cancelled);
            accepted = true;
            return outcome;
        }
        catch (OperationCanceledException) when (ct.IsCancellationRequested)
        {
            return new(AccessStatus.Cancelled);
        }
        finally
        {
            if (!accepted)
            {
                dialog.Cancel();
                try { (await worker.ConfigureAwait(false)).Dispose(); }
                catch { /* The original error or cancellation owns this path. */ }
            }
            // Cancellation callbacks are app code and may block. Do not retain the dialog for them.
            _ = EndHandlerAsync(handlerCancellation);
        }
    }

    private static async Task EndHandlerAsync(CancellationTokenSource source)
    {
        using (source)
        {
            try { await source.CancelAsync().ConfigureAwait(false); }
            catch (AggregateException) { /* A callback's cancellation failure cannot change the pairing result. */ }
        }
    }

    private static async Task Pump(PairingDialogHandle dialog, PairingHandler handler,
        CancellationToken handlerToken, CancellationToken ct, Task<AccessResult> worker)
    {
        (ulong Ticket, PairingKind Kind, Task<PairingReply> Reply)? pending = null;
        while (!worker.IsCompleted)
        {
            ct.ThrowIfCancellationRequested();
            if (pending is { } answer)
            {
                if (answer.Reply.IsCompleted)
                {
                    var reply = await answer.Reply.ConfigureAwait(false);
                    try { dialog.Reply(answer.Ticket, answer.Kind, reply); }
                    catch (Exception error) when (Ended(error)) { return; }
                    pending = null;
                }
            }
            else
            {
                (ulong Ticket, PairingPrompt Prompt)? challenge;
                try { challenge = dialog.Take(); }
                catch (Exception error) when (Ended(error)) { return; }
                if (challenge is { } item)
                {
                    var task = Task.Run(async () => await handler(item.Prompt, handlerToken).ConfigureAwait(false), handlerToken);
                    _ = task.ContinueWith(static failed => { _ = failed.Exception; }, CancellationToken.None,
                        TaskContinuationOptions.OnlyOnFaulted | TaskContinuationOptions.ExecuteSynchronously, TaskScheduler.Default);
                    pending = (item.Ticket, item.Prompt.Kind, task);
                }
            }
            await Task.WhenAny(worker, Task.Delay(10, ct)).ConfigureAwait(false);
        }
    }

    private static bool Ended(Exception error) => error is ALLBlueTimeoutException or ALLBlueOperationCanceledException
        or ALLBlueException { Code: ErrorCode.NotFound };
}

internal static unsafe partial class Native
{
    [LibraryImport("allblue", EntryPoint = "allblue_pairing_dialog_new")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int NewPairingDialog(uint timeoutMs, out nint dialog);

    [LibraryImport("allblue", EntryPoint = "allblue_request_access_with_pairing_dialog")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int RequestAccessWithPairingDialog(NativeAccessRequest* request,
        PairingDialogHandle dialog, out nint result);

    [LibraryImport("allblue", EntryPoint = "allblue_pairing_dialog_take")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int TakePairingPrompt(PairingDialogHandle dialog, out NativePairingPrompt* prompt);

    [LibraryImport("allblue", EntryPoint = "allblue_pairing_dialog_reply", StringMarshalling = StringMarshalling.Utf8)]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial int ReplyPairingPrompt(PairingDialogHandle dialog, ulong ticket, int decision, string? pin);

    [LibraryImport("allblue", EntryPoint = "allblue_pairing_prompt_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreePairingPrompt(NativePairingPrompt* prompt);

    [LibraryImport("allblue", EntryPoint = "allblue_pairing_dialog_cancel")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void CancelPairingDialog(PairingDialogHandle dialog);

    [LibraryImport("allblue", EntryPoint = "allblue_pairing_dialog_free")]
    [UnmanagedCallConv(CallConvs = [typeof(CallConvCdecl)])]
    internal static partial void FreePairingDialog(nint dialog);
}
