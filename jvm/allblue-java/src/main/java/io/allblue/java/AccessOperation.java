package io.allblue.java;

import io.allblue.core.*;
import io.allblue.core.endpoint.*;
import io.allblue.jni.AccessRecord;
import io.allblue.jni.CoreNative;
import java.nio.charset.StandardCharsets;
import java.util.Objects;
import java.util.concurrent.CompletableFuture;
import java.util.concurrent.CompletionException;

final class AccessOperation {
    private AccessOperation() {}

    static AccessResult run(AccessRequest request, boolean interactive, long control) {
        if (interactive && Objects.requireNonNull(request).pairingHandler() != null) {
            try { return ManagedPairing.submit(request).join(); }
            catch (CompletionException failure) {
                if (failure.getCause() instanceof RuntimeException) throw (RuntimeException)failure.getCause();
                if (failure.getCause() instanceof Error) throw (Error)failure.getCause();
                throw failure;
            }
        }
        return evaluate(request, interactive, control, 0);
    }

    static AccessResult evaluate(AccessRequest request, boolean interactive, long control, long dialog) {
        Endpoint endpoint = Objects.requireNonNull(request).endpoint();
        if (endpoint instanceof CustomEndpoint) return custom(request);
        try {
            return Desktop.call(() -> {
                long receipt;
                switch (request.operation()) {
                    case LOCAL_NETWORK:
                        receipt = CoreNative.localNetworkAccess(control, interactive);
                        break;
                    case DISCOVER:
                        receipt = CoreNative.discoveryAccess(request.transport().code(), control, interactive);
                        break;
                    default:
                        receipt = Desktop.endpointOperation(endpoint, control, interactive, request.operation().code(), dialog);
                }
                int kind = endpoint == null ? 0 : endpoint instanceof UdpEndpoint ? 6 : endpoint.transport().code();
                AccessRecord nativeResult = CoreNative.consumeAccess(receipt, kind);
                AccessStatus status = AccessStatus.fromCode(nativeResult.status);
                return new AccessResult(status, status == AccessStatus.READY ? resolved(endpoint, nativeResult) : null,
                        nativeResult.message == null ? null : new String(nativeResult.message, java.nio.charset.StandardCharsets.UTF_8));
            });
        } catch (ALLBlueException.Unsupported failure) {
            return new AccessResult(AccessStatus.UNSUPPORTED, null);
        }
    }

    static CompletableFuture<AccessResult> submit(AccessRequest request, boolean interactive) {
        if (interactive && Objects.requireNonNull(request).pairingHandler() != null)
            return ManagedPairing.submit(request);
        if (Objects.requireNonNull(request).endpoint() instanceof CustomEndpoint)
            return CompletableFuture.completedFuture(custom(request));
        final OpenOperation operation;
        try {
            operation = new OpenOperation(null);
        } catch (ALLBlueException.Unsupported failure) {
            return CompletableFuture.completedFuture(new AccessResult(AccessStatus.UNSUPPORTED, null));
        }
        CompletableFuture<AccessResult> completion = new CompletableFuture<AccessResult>() {
            @Override public boolean cancel(boolean interrupt) {
                boolean cancelled = super.cancel(interrupt);
                if (cancelled) operation.cancel();
                return cancelled;
            }
        };
        try {
            Desktop.IO.execute(() -> {
                try {
                    if (!completion.isDone()) completion.complete(run(request, interactive, operation.handle()));
                } catch (Throwable failure) {
                    completion.completeExceptionally(failure);
                } finally {
                    operation.close();
                }
            });
        } catch (RuntimeException failure) {
            operation.close();
            throw failure;
        }
        return completion;
    }

    private static AccessResult custom(AccessRequest request) {
        return request.operation() == AccessRequest.Operation.OPEN
                ? new AccessResult(AccessStatus.READY, request.endpoint())
                : new AccessResult(AccessStatus.UNSUPPORTED, null);
    }

    private static String text(byte[] value) {
        return value == null ? null : new String(value, StandardCharsets.UTF_8);
    }

    private static String requiredIdentity(String value) {
        if (value == null) throw new ALLBlueException.Internal("Missing prepared Access identity");
        return value;
    }

    private static Endpoint resolved(Endpoint endpoint, AccessRecord receipt) {
        String identity = text(receipt.identity);
        if (endpoint instanceof BleEndpoint) {
            BleEndpoint e = (BleEndpoint)endpoint;
            if (e.deviceId().equals(identity)) return e;
            return BleEndpoint.builder(requiredIdentity(identity)).profile(e.profile())
                    .serviceUuid(e.serviceUuid()).writeUuid(e.writeUuid()).notifyUuid(e.notifyUuid()).flowUuid(e.flowUuid())
                    .writeWithResponse(e.writeWithResponse()).writeMode(e.writeMode()).overrideChunkSize(e.overrideChunkSize())
                    .customFlow(e.customFlow()).connectTimeout(e.connectTimeout()).serviceSelectionOrder(e.serviceSelectionOrder())
                    .preferredMtu(e.preferredMtu()).writeStallTimeout(e.writeStallTimeout()).interChunkDelay(e.interChunkDelay())
                    .ivtFallbackOnCreditTimeout(e.ivtFallbackOnCreditTimeout()).profileCandidates(e.profileCandidates())
                    .ringCapacity(e.ringCapacity()).build();
        }
        if (endpoint instanceof ClassicEndpoint) {
            ClassicEndpoint e = (ClassicEndpoint)endpoint;
            String protocol = text(receipt.protocol);
            if (e.deviceId().equals(identity) && Objects.equals(e.mfiProtocol(), protocol)) return e;
            return ClassicEndpoint.builder(requiredIdentity(identity)).sppUuid(e.sppUuid()).rfcommChannel(e.rfcommChannel())
                    .mfiProtocol(protocol).secure(e.secure()).connectTimeout(e.connectTimeout())
                    .overflowPolicy(e.overflowPolicy()).ringCapacity(e.ringCapacity()).build();
        }
        if (endpoint instanceof UsbEndpoint) {
            UsbEndpoint e = (UsbEndpoint)endpoint;
            if (Objects.equals(e.deviceId(), identity)) return e;
            return UsbEndpoint.builder(e.vid(), e.pid()).deviceId(identity).serialNumber(e.serialNumber())
                    .configurationValue(e.configurationValue()).alternateSetting(e.alternateSetting())
                    .detachKernelDriver(e.detachKernelDriver()).interfaceNumber(e.interfaceNumber())
                    .inEndpoint(e.inEndpoint()).outEndpoint(e.outEndpoint()).backend(e.backend())
                    .openTimeout(e.openTimeout()).androidFd(e.androidFd())
                    .zeroLengthInPolicy(e.zeroLengthInPolicy()).ringCapacity(e.ringCapacity()).build();
        }
        if (endpoint instanceof SerialEndpoint) {
            SerialEndpoint e = (SerialEndpoint)endpoint;
            if (e.path().equals(identity)) return e;
            return SerialEndpoint.builder(requiredIdentity(identity)).baudRate(e.baudRate()).dataBits(e.dataBits())
                    .parity(e.parity()).stopBits(e.stopBits()).flowControl(e.flowControl()).vid(e.vid()).pid(e.pid())
                    .androidFd(e.androidFd()).ringCapacity(e.ringCapacity()).build();
        }
        return endpoint;
    }
}
