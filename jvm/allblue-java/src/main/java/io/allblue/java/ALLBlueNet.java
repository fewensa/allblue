package io.allblue.java;

import io.allblue.core.NetInterface;
import io.allblue.core.NetworkBinding;
import io.allblue.jni.NetNative;
import java.util.ArrayList;
import java.util.Collections;
import java.util.List;

public final class ALLBlueNet {
    private ALLBlueNet() {}

    public static List<NetInterface> interfaces() {
        return Desktop.call(() -> {
            List<NetInterface> rows = new ArrayList<>();
            NetInterface.Kind[] kinds = NetInterface.Kind.values();
            NetNative.interfaces((names, nums, response, keys, values) -> {
                int kind = (int)nums[3];
                rows.add(new NetInterface(new NetworkBinding(Net.text(names[0]), nums[0], Net.text(names[1]), nums[1]),
                        (int)nums[2], kind >= 0 && kind < kinds.length ? kinds[kind] : NetInterface.Kind.UNKNOWN));
            });
            return Collections.unmodifiableList(rows);
        });
    }
}
