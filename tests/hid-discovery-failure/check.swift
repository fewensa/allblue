import ALLBlueHid

@main
struct Check {
    static func main() async throws {
        var devices = ALLBlueHidDevice.discover().makeAsyncIterator()
        do {
            _ = try await devices.next()
            fatalError("Expected terminal HID error")
        } catch let error as ALLBlueHidError {
            precondition(error.code == .io && error.message == "HID arrival monitor failed")
        }
    }
}
