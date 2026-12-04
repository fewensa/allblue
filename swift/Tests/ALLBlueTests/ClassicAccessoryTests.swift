import XCTest
@testable import ALLBlue

final class ClassicAccessoryTests: XCTestCase {
    @MainActor
    func testAccessoryHostCapability() async throws {
        #if !os(iOS)
        do {
            try await ALLBlueClassic.showAccessoryPicker()
            XCTFail("Expected unsupported picker")
        } catch let error as ALLBlueError {
            XCTAssertEqual(error.code, .unsupported)
        }
        #endif
        #if !os(iOS) && !os(macOS)
        XCTAssertThrowsError(try ALLBlueClassic.watchAccessories()) {
            XCTAssertEqual(($0 as? ALLBlueError)?.code, .unsupported)
        }
        #endif
    }
}
