package io.allblue.android;

import org.junit.runners.model.FrameworkMethod;
import org.junit.runners.model.InitializationError;
import org.robolectric.RobolectricTestRunner;
import org.robolectric.internal.bytecode.InstrumentationConfiguration;

/**
 * Robolectric runner that keeps the native JNI layer ({@code io.allblue.jni.*}) and pure-Java
 * core API ({@code io.allblue.core.*}, {@code io.allblue.java.*}) in the parent JVM classloader.
 *
 * <p>This allows multiple Robolectric SDK sandboxes (for example API 30 and API 34) in the same
 * test JVM to share a single native load of {@code liballblue_jni.so} and {@code liballblue_ffi.so}
 * without triggering {@link UnsatisfiedLinkError} across sandbox classloaders.
 */
public final class AllBlueRobolectricRunner extends RobolectricTestRunner {

    public AllBlueRobolectricRunner(Class<?> testClass) throws InitializationError {
        super(testClass);
    }

    @Override
    protected InstrumentationConfiguration createClassLoaderConfig(FrameworkMethod method) {
        InstrumentationConfiguration.Builder builder =
                new InstrumentationConfiguration.Builder(super.createClassLoaderConfig(method));
        builder.doNotAcquirePackage("io.allblue.jni.");
        builder.doNotAcquirePackage("io.allblue.core.");
        builder.doNotAcquirePackage("io.allblue.java.");
        return builder.build();
    }
}
