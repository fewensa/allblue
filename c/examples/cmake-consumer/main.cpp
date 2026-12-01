#include <allblue/allblue.hpp>
#include <allblue/allblue_hid.hpp>

int main() {
    return allblue_abi_version() == ALLBLUE_ABI_VERSION &&
           allblue::hid::ALLBlueHidDevice::devices_nothrow().ok() ? 0 : 1;
}
