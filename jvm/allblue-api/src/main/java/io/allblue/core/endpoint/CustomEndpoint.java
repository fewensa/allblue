package io.allblue.core.endpoint;

import io.allblue.core.CustomDriver;
import io.allblue.core.Transport;
import java.util.Objects;

/** Ownership is accepted immediately before attach. Borrowed connections remain open after detach. */
public final class CustomEndpoint implements Endpoint {
    public enum Ownership { BORROWED, TRANSFERRED }
    private final CustomDriver driver;
    private final Ownership ownership;

    public CustomEndpoint(CustomDriver driver) { this(driver, Ownership.BORROWED); }
    public CustomEndpoint(CustomDriver driver, Ownership ownership) {
        this.driver = Objects.requireNonNull(driver);
        this.ownership = Objects.requireNonNull(ownership);
    }
    public CustomDriver driver() { return driver; }
    public Ownership ownership() { return ownership; }
    @Override public Transport transport() { return driver.transport(); }
}
