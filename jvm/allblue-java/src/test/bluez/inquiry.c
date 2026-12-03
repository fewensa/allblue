#include <gio/gio.h>

#define ADAPTER "/org/bluez/hci0"
#define PROPERTIES "org.freedesktop.DBus.Properties"
#define OBJECTS "org.freedesktop.DBus.ObjectManager"
#define PEER ADAPTER "/cached"
#define FIRST PEER "/service01"
#define KNOWN PEER "/service02"
#define CHAR_IFACE "org.bluez.GattCharacteristic1"
#define GATT_UUID(n) "0000" n "-0000-1000-8000-00805f9b34fb"
#define SERVICE(path, uuid) "'" path "': {'org.bluez.GattService1': {'UUID': <'" GATT_UUID(uuid) "'>}}"
#define CHAR(path, uuid, flags) "'" path "': {'" CHAR_IFACE "': {'UUID': <'" GATT_UUID(uuid) "'>, 'Flags': <[" flags "]>}}"
#define SPP "00001101-0000-1000-8000-00805f9b34fb"

static const char xml[] =
    "<node><interface name='" OBJECTS "'><method name='GetManagedObjects'>"
    "<arg type='a{oa{sa{sv}}}' direction='out'/></method></interface>"
    "<interface name='org.bluez.Adapter1'><method name='StartDiscovery'/>"
    "<method name='StopDiscovery'/><method name='SetDiscoveryFilter'>"
    "<arg type='a{sv}' direction='in'/></method></interface>"
    "<interface name='org.bluez.Device1'><method name='Disconnect'/></interface>"
    "<interface name='" CHAR_IFACE "'><method name='StartNotify'/><method name='StopNotify'/>"
    "<method name='WriteValue'><arg type='ay' direction='in'/><arg type='a{sv}' direction='in'/>"
    "</method></interface></node>";

static GVariant *parse(const char *type, const char *text) {
    GError *error = NULL;
    GVariant *value = g_variant_parse(G_VARIANT_TYPE(type), text, NULL, NULL, &error);
    if (!value) g_error("%s", error->message);
    return value;
}

static void method(GDBusConnection *bus, const char *sender, const char *path, const char *iface,
                   const char *name, GVariant *args, GDBusMethodInvocation *call, gpointer context) {
    if (g_str_equal(name, "GetManagedObjects")) {
        g_dbus_method_invocation_return_value(call, parse("(a{oa{sa{sv}}})",
            "({'" ADAPTER "': {'org.bluez.Adapter1': {'Powered': <true>}},"
            "'" ADAPTER "/cached': {'org.bluez.Device1': {'Address': <'cached'>,"
            "'UUIDs': <['" SPP "']>, 'Connected': <true>, 'ServicesResolved': <true>}},"
            SERVICE(FIRST, "a000") "," CHAR(FIRST "/char01", "a001", "'notify','write','write-without-response'") ","
            CHAR(FIRST "/char02", "a002", "'write','write-without-response'") ","
            SERVICE(KNOWN, "ff00") "," CHAR(KNOWN "/char01", "ff01", "'notify'") ","
            CHAR(KNOWN "/char02", "ff02", "'write','write-without-response'") "},)"));
        return;
    }
    if (g_str_equal(name, "WriteValue")) {
        GVariant *bytes, *options;
        const char *type = NULL;
        g_variant_get(args, "(@ay@a{sv})", &bytes, &options);
        gsize count;
        const guint8 *payload = g_variant_get_fixed_array(bytes, &count, 1);
        gboolean ok = count == 1 && g_variant_lookup(options, "type", "&s", &type);
        if (ok) {
            switch (*payload) {
                case 1: ok = g_str_equal(path, FIRST "/char01") && g_str_equal(type, "request"); break;
                case 2: ok = g_str_equal(path, FIRST "/char02") && g_str_equal(type, "command"); break;
                case 3: ok = g_str_equal(path, KNOWN "/char02") && g_str_equal(type, "command"); break;
                default: ok = FALSE;
            }
        }
        g_variant_unref(bytes);
        g_variant_unref(options);
        if (!ok) {
            g_dbus_method_invocation_return_dbus_error(call, "org.bluez.Error.Failed", "Unexpected GATT write");
            return;
        }
    }
    g_dbus_method_invocation_return_value(call, NULL);
    if (g_str_equal(name, "StartDiscovery")) {
        g_dbus_connection_emit_signal(bus, NULL, "/", OBJECTS, "InterfacesAdded",
            parse("(oa{sa{sv}})", "('" ADAPTER "/live', {'org.bluez.Device1':"
                  "{'Address': <'live'>, 'UUIDs': <['" SPP "']>}})"), NULL);
        g_dbus_connection_emit_signal(bus, NULL, ADAPTER, PROPERTIES, "PropertiesChanged",
            parse("(sa{sv}as)", "('org.bluez.Adapter1', {'Discovering': <false>}, [])"), NULL);
    }
}

int main(void) {
    GError *error = NULL;
    GDBusConnection *bus = g_bus_get_sync(G_BUS_TYPE_SESSION, NULL, &error);
    if (!bus) g_error("%s", error->message);
    GDBusNodeInfo *node = g_dbus_node_info_new_for_xml(xml, &error);
    const GDBusInterfaceVTable vtable = { .method_call = method };
    const char *paths[] = {"/", ADAPTER, PEER, FIRST "/char01", FIRST "/char02", KNOWN "/char01", KNOWN "/char02"};
    for (unsigned i = 0; i < G_N_ELEMENTS(paths); ++i) {
        if (!g_dbus_connection_register_object(bus, paths[i], node->interfaces[MIN(i, 3)], &vtable, NULL, NULL, &error))
            g_error("%s", error->message);
    }
    g_bus_own_name_on_connection(bus, "org.bluez", G_BUS_NAME_OWNER_FLAGS_NONE, NULL, NULL, NULL, NULL);
    g_main_loop_run(g_main_loop_new(NULL, FALSE));
    return 0;
}
