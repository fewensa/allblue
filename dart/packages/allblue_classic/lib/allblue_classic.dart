/// Modular Bluetooth Classic (RFCOMM SPP & Apple MFi) transport plugin.
library;

export 'package:allblue_core/allblue_core.dart'
    show
        ALLBlueChannel,
        ChannelDisconnectReason,
        DisconnectKind,
        DisconnectReason,
        DisconnectReasonSource,
        ALLBlueDevice,
        AccessoryEvent,
        ALLBlueEndpoint,
        ALLBlueException,
        ClassicDetail,
        OverflowPolicy,
        ClassicDiscoveryOptions,
        ClassicEndpoint,
        ConnectionState,
        DeviceFilter,
        Transport,
        WriteMode;

export 'src/classic_transport.dart';
export 'src/classic_web_driver.dart';
