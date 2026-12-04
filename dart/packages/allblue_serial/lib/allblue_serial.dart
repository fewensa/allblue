/// Modular Serial / UART transport plugin for ALLBlue with Web Serial + WASM support.
library;

export 'package:allblue_core/allblue_core.dart'
    show
        ALLBlueChannel,
        ChannelWriteReporting,
        WriteOutcome,
        WriteReport,
        WriteConfirmation,
        ChannelDisconnectReason,
        DisconnectKind,
        DisconnectReason,
        DisconnectReasonSource,
        ALLBlueDevice,
        ALLBlueEndpoint,
        ALLBlueException,
        ConnectionState,
        CustomFlowConfig,
        DeviceFilter,
        FlowDecision,
        SerialDetail,
        SerialEndpoint,
        SerialFlowControl,
        SerialParity,
        SerialStopBits,
        Transport,
        WriteMode;

export 'src/serial_transport.dart';
export 'src/wasm/serial_wasm_abi.dart';
export 'src/wasm/serial_wasm_channel.dart';
export 'src/web/serial_web_driver.dart';
export 'src/web/serial_web_stub.dart'
    if (dart.library.js_interop) 'src/web/serial_web_interop.dart'
    show createBrowserSerialWebDriver, loadSerialWasmAbi;
