/// Modular USB transport plugin for ALLBlue with Flutter WebUSB + WASM support.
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
        Transport,
        ZeroLengthInPolicy,
        UsbBackend,
        UsbDetail,
        UsbInterfaceDescriptor,
        UsbHotplugEvent,
        UsbHotplugKind,
        UsbEndpoint,
        WriteMode;

export 'src/usb_transport.dart';
export 'src/wasm/usb_wasm_abi.dart';
export 'src/wasm/usb_wasm_channel.dart';
export 'src/web/usb_web_driver.dart';
export 'src/web/usb_web_stub.dart'
    if (dart.library.js_interop) 'src/web/usb_web_interop.dart'
    show createBrowserUsbWebDriver, loadUsbWasmAbi;
