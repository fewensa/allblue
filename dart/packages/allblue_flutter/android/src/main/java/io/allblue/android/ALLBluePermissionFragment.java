package io.allblue.android;

import android.app.Fragment;
import android.content.pm.PackageManager;
import android.os.Bundle;

/** Delivers a scoped permission result without reserving request codes on the host Activity. */
public final class ALLBluePermissionFragment extends Fragment {
    static ALLBluePermissionFragment create(int ticket, String nonce) {
        ALLBluePermissionFragment fragment = new ALLBluePermissionFragment();
        Bundle args = new Bundle();
        args.putInt("ticket", ticket);
        args.putString("nonce", nonce);
        fragment.setArguments(args);
        return fragment;
    }

    @Override public void onCreate(Bundle saved) {
        super.onCreate(saved);
        String[] permissions = ALLBlueBluetoothAccess.permissions(ticket(), nonce());
        if (permissions == null || permissions.length == 0) { complete(ALLBlueBluetoothAccess.READY); return; }
        if (saved != null) return;
        try { requestPermissions(permissions, 1); }
        catch (SecurityException | IllegalStateException e) { complete(ALLBlueBluetoothAccess.CONFIGURATION); }
    }

    @Override public void onRequestPermissionsResult(int code, String[] permissions, int[] grants) {
        super.onRequestPermissionsResult(code, permissions, grants);
        if (code != 1) return;
        int result = grants.length == 0 ? ALLBlueBluetoothAccess.CANCELLED : ALLBlueBluetoothAccess.READY;
        for (int grant : grants) {
            if (grant != PackageManager.PERMISSION_GRANTED) result = ALLBlueBluetoothAccess.DENIED;
        }
        complete(result);
    }

    private int ticket() { return getArguments().getInt("ticket"); }
    private String nonce() { return getArguments().getString("nonce"); }
    private void complete(int state) {
        ALLBlueBluetoothAccess.completed(ticket(), nonce(), state);
        if (getFragmentManager() != null) {
            getFragmentManager().beginTransaction().remove(this).commitAllowingStateLoss();
        }
    }

    @Override public void onDestroy() {
        ALLBlueBluetoothAccess.completed(ticket(), nonce(), ALLBlueBluetoothAccess.CANCELLED);
        super.onDestroy();
    }
}
