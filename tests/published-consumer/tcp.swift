import ALLBlue
import Foundation

func exchange() async throws {
    let port = UInt16(ProcessInfo.processInfo.environment["TCP_PORT"]!)!
    let channel = try await ALLBlue.open(TcpEndpoint(host: "127.0.0.1", port: port))
    defer { channel.close() }
    try await channel.write(Data([0x41]))
    let response = try await channel.readExact(length: 1, timeout: 5)
    precondition(response == Data([0x42]))
}

try await exchange()
