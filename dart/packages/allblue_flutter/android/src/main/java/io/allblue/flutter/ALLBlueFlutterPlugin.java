package io.allblue.flutter;

import io.allblue.android.ALLBlueAndroidHost;
import io.flutter.embedding.engine.plugins.FlutterPlugin;
import io.flutter.embedding.engine.plugins.activity.ActivityAware;
import io.flutter.embedding.engine.plugins.activity.ActivityPluginBinding;

/** Provides the host context and foreground activity to the Android transports. */
public final class ALLBlueFlutterPlugin implements FlutterPlugin, ActivityAware {
    @Override public void onAttachedToEngine(FlutterPluginBinding binding) {
        System.loadLibrary("allblue");
        ALLBlueAndroidHost.initialize(binding.getApplicationContext());
    }

    @Override public void onDetachedFromEngine(FlutterPluginBinding binding) {}

    @Override public void onAttachedToActivity(ActivityPluginBinding binding) {
        ALLBlueAndroidHost.setCurrentActivity(binding.getActivity());
    }

    @Override public void onDetachedFromActivity() {
        ALLBlueAndroidHost.setCurrentActivity(null);
    }

    @Override public void onDetachedFromActivityForConfigChanges() { onDetachedFromActivity(); }
    @Override public void onReattachedToActivityForConfigChanges(ActivityPluginBinding binding) {
        onAttachedToActivity(binding);
    }
}
