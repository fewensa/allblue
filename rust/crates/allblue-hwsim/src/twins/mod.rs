pub mod ble_fsc_custom;
pub mod ble_ivt_ff03;
pub mod classic_spp;
pub mod faults;
pub mod hid_devices;
pub mod usb_devices;
pub mod usb_proto;
mod usb_serial_bridge;
pub mod usb_serial_chips;

pub use ble_fsc_custom::{
    decode_custom_flow_frame, encode_custom_flow_frame, CustomFlow1000Twin, FscLayout, FscUartTwin,
    BLE_PROFILE_CUSTOM, BLE_PROFILE_FSC, CUSTOM_FLOW_CTRL_UUID, CUSTOM_FLOW_FRAME_MAGIC,
    CUSTOM_FLOW_NOTIFY_UUID, CUSTOM_FLOW_SERVICE_UUID, CUSTOM_FLOW_WRITE_UUID, FSC_COMBINED_UUID,
    FSC_NOTIFY_UUID, FSC_SERVICE_UUID, FSC_WRITE_UUID, WRITE_MODE_CUSTOM_FLOW,
};
pub use ble_ivt_ff03::{
    encode_ff03_credit, encode_ff03_mtu, BleAdvertisement, CreditReplenishPolicy, GattNotification,
    IvtFf00NoFf03Twin, IvtFf00WithFf03Twin, IvtFf03Config, BLE_PROFILE_AUTO, BLE_PROFILE_IVT_FF00,
    CCCD_DESCRIPTOR_UUID, CCCD_DISABLE, CCCD_NOTIFY_ENABLE, DEFAULT_COMPANY_ID,
    DEFAULT_IVT_INITIAL_CREDITS, DEFAULT_IVT_MTU, IVT_FLOW_UUID, IVT_NOTIFY_UUID, IVT_SERVICE_UUID,
    IVT_WRITE_UUID, WRITE_MODE_CHUNKED, WRITE_MODE_IVT_FF03,
};
pub use classic_spp::{SppMode, SppRfcommTwin, SPP_CUSTOM_VENDOR_UUID, SPP_STANDARD_UUID};
pub use faults::{
    build_manufacturer_mac_data, extract_manufacturer_mac, FragmentationPattern, MacByteOrder,
    NakInjector, TwinError, TwinResult,
};
pub use hid_devices::{
    HidNumberedTwin, HidReportFrame, HidUnnumbered0x00Twin, HID_DEFAULT_USAGE, HID_DEFAULT_VID,
    HID_NUMBERED_DESCRIPTOR, HID_NUMBERED_FEATURE_ID, HID_NUMBERED_FEATURE_LEN,
    HID_NUMBERED_INPUT_ID, HID_NUMBERED_INPUT_LEN, HID_NUMBERED_OUTPUT_ID, HID_NUMBERED_OUTPUT_LEN,
    HID_NUMBERED_PID, HID_UNNUMBERED_DESCRIPTOR, HID_UNNUMBERED_FEATURE_LEN,
    HID_UNNUMBERED_INPUT_LEN, HID_UNNUMBERED_OUTPUT_LEN, HID_UNNUMBERED_PID, HID_VENDOR_USAGE_PAGE,
};
pub use usb_devices::{
    UsbPrinter0x07Twin, UsbVendor0xFFTwin, DEFAULT_PRINTER_EP_IN, DEFAULT_PRINTER_EP_OUT,
    DEFAULT_PRINTER_PID, DEFAULT_PRINTER_PORT_STATUS, DEFAULT_PRINTER_VID, DEFAULT_VENDOR_PID,
    DEFAULT_VENDOR_VID, PRINTER_REQ_GET_DEVICE_ID, PRINTER_REQ_GET_PORT_STATUS,
    PRINTER_REQ_SOFT_RESET, USB_CLASS_PRINTER, USB_CLASS_VENDOR, USB_PRINTER_PROTOCOL_BIDIR,
    USB_PRINTER_SUBCLASS,
};
pub use usb_proto::{
    encode_config_descriptor, encode_langid_descriptor, encode_string_descriptor,
    handle_standard_get_descriptor, UsbDeviceIdentity, UsbEndpointDesc, UsbInterfaceDesc,
    UsbSetupPacket, UsbTransferType, USB_DIR_IN, USB_DIR_OUT, USB_DT_CONFIG, USB_DT_DEVICE,
    USB_DT_ENDPOINT, USB_DT_INTERFACE, USB_DT_STRING, USB_RECIP_DEVICE, USB_RECIP_ENDPOINT,
    USB_RECIP_INTERFACE, USB_RECIP_MASK, USB_REQ_GET_DESCRIPTOR, USB_REQ_GET_INTERFACE,
    USB_REQ_SET_CONFIGURATION, USB_REQ_SET_INTERFACE, USB_TYPE_CLASS, USB_TYPE_MASK,
    USB_TYPE_STANDARD, USB_TYPE_VENDOR,
};
pub use usb_serial_chips::{
    CdcAcmChipTwin, Ch340ChipTwin, Cp210xChipTwin, FtdiChipTwin, ModemLines, SerialLineCoding,
    SerialParity, SerialStopBits, CDC_ACM_PID, CDC_ACM_VID, CH340_PID, CH340_VID, CP210X_PID,
    CP210X_VID, FTDI_DEFAULT_MODEM_STATUS, FTDI_FS_PACKET_SIZE, FTDI_HS_PACKET_SIZE,
    FTDI_PID_FT232R, FTDI_VID, USB_CLASS_CDC_COMM, USB_CLASS_CDC_DATA, USB_SUBCLASS_ACM,
};
