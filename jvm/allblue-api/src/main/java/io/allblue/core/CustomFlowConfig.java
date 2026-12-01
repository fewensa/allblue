package io.allblue.core;

import java.util.Objects;

public final class CustomFlowConfig {
    @FunctionalInterface
    public interface FlowPacketParser { FlowDecision parse(byte[] packet); }

    private final int initialCredits;
    private final int initialMtu;
    private final FlowPacketParser parser;

    public CustomFlowConfig(int initialCredits, int initialMtu, FlowPacketParser parser) {
        if (initialCredits < 0 || initialMtu < 0) throw new IllegalArgumentException("Negative flow limit");
        this.initialCredits = initialCredits;
        this.initialMtu = initialMtu;
        this.parser = Objects.requireNonNull(parser);
    }
    public int initialCredits() { return initialCredits; }
    public int initialMtu() { return initialMtu; }
    public FlowPacketParser parser() { return parser; }
}
