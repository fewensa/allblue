import CALLBlueHid
import Foundation

public struct HidInputReport: Equatable, Sendable {
    public let reportId: UInt8
    public let data: Data
    public init(reportId: UInt8, data: Data) {
        self.reportId = reportId
        self.data = data
    }
}

public enum HidBus: Int32, Sendable { case unknown, usb, bluetooth, bleHogp }

public struct ALLBlueHidInfo: Sendable {
    public let id, path: String
    public let vid, pid, releaseNumber, usagePage, usage: UInt16
    public let busType: HidBus
    public let serialNumber, manufacturer, product: String?
    public let maxInputReportLength, maxOutputReportLength, maxFeatureReportLength: Int

    init?(_ raw: allblue_hid_info_t) {
        guard let id = raw.id, let path = raw.path else { return nil }
        self.id = String(cString: id)
        self.path = String(cString: path)
        vid = raw.vid
        pid = raw.pid
        releaseNumber = raw.release_number
        usagePage = raw.usage_page
        usage = raw.usage
        busType = HidBus(rawValue: raw.bus_type) ?? .unknown
        serialNumber = raw.serial_number.map { String(cString: $0) }
        manufacturer = raw.manufacturer.map { String(cString: $0) }
        product = raw.product.map { String(cString: $0) }
        maxInputReportLength = raw.max_input_report_len
        maxOutputReportLength = raw.max_output_report_len
        maxFeatureReportLength = raw.max_feature_report_len
    }
}
