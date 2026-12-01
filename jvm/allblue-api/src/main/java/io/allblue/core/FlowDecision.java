package io.allblue.core;

public final class FlowDecision {
    public static final FlowDecision NO_CHANGE = new FlowDecision(0, 0);
    private final int creditDelta;
    private final int newMtu;

    public FlowDecision(int creditDelta, int newMtu) {
        this.creditDelta = creditDelta;
        this.newMtu = newMtu;
    }
    public int creditDelta() { return creditDelta; }
    public int newMtu() { return newMtu; }
}
