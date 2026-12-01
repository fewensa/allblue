package io.allblue.android;

import static org.junit.jupiter.api.Assertions.assertEquals;
import static org.junit.jupiter.api.Assertions.assertNotNull;
import static org.junit.jupiter.api.Assertions.assertSame;
import static org.junit.jupiter.api.Assertions.assertThrows;

import android.app.Application;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.content.IntentFilter;
import android.hardware.usb.UsbManager;
import java.util.concurrent.atomic.AtomicInteger;
import org.junit.jupiter.api.AfterEach;
import org.junit.jupiter.api.Test;

final class ALLBlueUsbBridgeTest {
    @AfterEach void reset() {
        ALLBlueAndroidHost.resetForTesting();
    }

    @Test void permissionIntentsUseTheApplicationPackageAndSdkFlags() {
        AtomicInteger queries = new AtomicInteger();
        ALLBlueAndroidHost.initialize(new Application() {
            @Override public Context getApplicationContext() { return this; }
            @Override public String getPackageName() {
                queries.incrementAndGet();
                return "io.allblue.test";
            }
        });
        for (int sdk : new int[] {29, 31, 33, 34}) {
            ALLBlueAndroidHost.setSdkIntForTesting(sdk);
            assertNotNull(ALLBlueUsbBridge.permissionIntent("io.allblue.test.permission"));
            assertEquals(PendingIntent.FLAG_UPDATE_CURRENT | (sdk >= 31 ? PendingIntent.FLAG_MUTABLE : 0),
                    ALLBlueUsbBridge.pendingIntentFlags());
        }
        assertEquals(4, queries.get());
    }

    private static final class ReceiverContext extends Application {
        BroadcastReceiver receiver;
        int releases;

        @Override public Context getApplicationContext() { return this; }

        @Override public Intent registerReceiver(BroadcastReceiver r, IntentFilter f, int flags) {
            assertEquals(Context.RECEIVER_NOT_EXPORTED, flags);
            receiver = r;
            return null;
        }

        @Override public void unregisterReceiver(BroadcastReceiver r) {
            assertSame(receiver, r);
            receiver = null;
            releases++;
        }

        void reply(String action, boolean granted) {
            receiver.onReceive(this, new Intent() {
                @Override public String getAction() { return action; }
                @Override public boolean getBooleanExtra(String key, boolean fallback) {
                    assertEquals(UsbManager.EXTRA_PERMISSION_GRANTED, key);
                    return granted;
                }
            });
        }
    }

    @Test void receiversHandleOneReplyAndReleaseOnEveryExit() throws InterruptedException {
        ReceiverContext app = new ReceiverContext();
        ALLBlueAndroidHost.initialize(app);
        ALLBlueAndroidHost.setSdkIntForTesting(34);
        String action = "io.allblue.test.permission";
        assertEquals(-4, ALLBlueUsbBridge.awaitPermission(action, 0,
                () -> app.reply("io.allblue.test.other", true)));
        assertEquals(-3, ALLBlueUsbBridge.awaitPermission(action, 0, () -> {
            app.reply(action, false);
            app.reply(action, true);
        }));
        assertEquals(0, ALLBlueUsbBridge.awaitPermission(action, 0, () -> app.reply(action, true)));
        assertThrows(SecurityException.class, () -> ALLBlueUsbBridge.awaitPermission(action, 0,
                () -> { throw new SecurityException("Permission request failed"); }));
        assertEquals(4, app.releases);
    }

    @Test void descriptorsRetainTheirOwnConnectionUntilClosed() {
        AtomicInteger closes = new AtomicInteger();
        assertEquals(11, ALLBlueUsbBridge.retain(11, closes::incrementAndGet));
        assertEquals(0, closes.get());
        ALLBlueUsbBridge.closeConnection(11);
        ALLBlueUsbBridge.closeConnection(11);
        assertEquals(1, closes.get());
        assertEquals(-9, ALLBlueUsbBridge.retain(-1, closes::incrementAndGet));
        assertEquals(2, closes.get());
    }
}
