package io.allblue.core;

public class ALLBlueException extends RuntimeException {
    private final int code;

    protected ALLBlueException(int code, String message) {
        super(message);
        this.code = code;
    }
    public int code() { return code; }

    public static ALLBlueException fromStatus(int code, String message) {
        switch (code) {
            case -1: return new InvalidArgument(message);
            case -2: return new NotFound(message);
            case -3: return new Permission(message);
            case -4: return new Timeout(message);
            case -5: return new Disconnected(message);
            case -6: return new PacketTooBig(message);
            case -7: return new Unsupported(message);
            case -8: return new Busy(message);
            case -9: return new Io(message);
            case -10: return new Internal(message);
            case ErrorCode.CANCELLED: return new Cancelled(message);
            default: return new ALLBlueException(code, message);
        }
    }

    public static final class InvalidArgument extends ALLBlueException {
        public InvalidArgument(String message) { super(-1, message); }
    }
    public static final class NotFound extends ALLBlueException {
        public NotFound(String message) { super(-2, message); }
    }
    public static final class Permission extends ALLBlueException {
        public Permission(String message) { super(-3, message); }
    }
    public static final class Timeout extends ALLBlueException {
        public Timeout(String message) { super(-4, message); }
    }
    public static final class Disconnected extends ALLBlueException {
        public Disconnected(String message) { super(-5, message); }
    }
    public static final class PacketTooBig extends ALLBlueException {
        public PacketTooBig(String message) { super(-6, message); }
    }
    public static final class Unsupported extends ALLBlueException {
        public Unsupported(String message) { super(-7, message); }
    }
    public static final class Busy extends ALLBlueException {
        public Busy(String message) { super(-8, message); }
    }
    public static final class Io extends ALLBlueException {
        public Io(String message) { super(-9, message); }
    }
    public static final class Internal extends ALLBlueException {
        public Internal(String message) { super(-10, message); }
    }
    public static final class Cancelled extends ALLBlueException {
        public Cancelled(String message) { super(ErrorCode.CANCELLED, message); }
    }
}
