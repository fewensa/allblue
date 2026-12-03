package io.allblue.core;

public final class ClassicDiscoveryOptions {
    private final boolean includeCached;
    public ClassicDiscoveryOptions() { this(true); }
    public ClassicDiscoveryOptions(boolean includeCached) { this.includeCached = includeCached; }
    public boolean includeCached() { return includeCached; }
}
