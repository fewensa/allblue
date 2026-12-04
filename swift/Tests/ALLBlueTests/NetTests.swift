import CALLBlue
import Foundation
import XCTest
@testable import ALLBlue
#if canImport(Darwin)
import Darwin
private let stream = SOCK_STREAM, datagram = SOCK_DGRAM
#else
import Glibc
private let stream = Int32(SOCK_STREAM.rawValue), datagram = Int32(SOCK_DGRAM.rawValue)
#endif

private let local = "127.0.0.1"
private struct SocketFailure: Error { let code: Int32 }
@discardableResult private func checked<T: SignedInteger>(_ result: T) throws -> T {
    guard result >= 0 else { throw SocketFailure(code: errno) }
    return result
}

// The kernel assigns the port while the test holds the socket open.
private final class Peer {
    let fd: Int32
    let port: UInt16

    init(_ kind: Int32, listening: Bool = true) throws {
        let socketFd = try checked(socket(AF_INET, kind, 0))
        do {
            var timeout = timeval(tv_sec: 4, tv_usec: 0)
            try checked(setsockopt(socketFd, SOL_SOCKET, SO_RCVTIMEO, &timeout, socklen_t(MemoryLayout.size(ofValue: timeout))))
            var address = sockaddr_in()
            address.sin_family = sa_family_t(AF_INET)
            address.sin_addr.s_addr = inet_addr(local)
            var size = socklen_t(MemoryLayout.size(ofValue: address))
            try withUnsafeMutablePointer(to: &address) { ptr in
                try ptr.withMemoryRebound(to: sockaddr.self, capacity: 1) { p in
                    try checked(bind(socketFd, p, size))
                    try checked(getsockname(socketFd, p, &size))
                }
            }
            if kind == stream && listening { try checked(listen(socketFd, 1)) }
            fd = socketFd
            port = UInt16(bigEndian: address.sin_port)
        } catch { _ = close(socketFd); throw error }
    }
    deinit { _ = close(fd) }

    func reply(to expected: Data, with response: Data) throws {
        var address = sockaddr_storage()
        var size = socklen_t(MemoryLayout.size(ofValue: address))
        var bytes = [UInt8](repeating: 0, count: 128)
        try withUnsafeMutablePointer(to: &address) { address in
            try address.withMemoryRebound(to: sockaddr.self, capacity: 1) { peer in
                let received = try checked(recvfrom(fd, &bytes, bytes.count, 0, peer, &size))
                XCTAssertEqual(Data(bytes.prefix(received)), expected)
                let sent = try response.withUnsafeBytes { try checked(sendto(fd, $0.baseAddress, $0.count, 0, peer, size)) }
                XCTAssertEqual(sent, response.count)
            }
        }
    }
}

private func first(_ stream: AsyncThrowingStream<ALLBlueDevice, Error>) async throws -> ALLBlueDevice {
    try await withThrowingTaskGroup(of: ALLBlueDevice.self) { group in
        group.addTask {
            for try await device in stream { return device }
            throw CancellationError()
        }
        group.addTask {
            try await Task.sleep(nanoseconds: 4_000_000_000)
            throw SocketFailure(code: ETIMEDOUT)
        }
        defer { group.cancelAll() }
        return try await group.next()!
    }
}

final class NetTests: XCTestCase, @unchecked Sendable {
    func testBoundedDiscoveryStopsAfterTheAcceptedReply() async throws {
        let interfaces = try await ALLBlueNet.interfaces()
        let link = try XCTUnwrap(interfaces.first { $0.binding.localIp == local })
        XCTAssertEqual(link.kind, .loopback)
        XCTAssertLessThanOrEqual(link.prefixLength, 32)
        let first = try Peer(datagram), second = try Peer(datagram), late = try Peer(datagram)
        let query = Data([42]), valid = Data([21])
        let responder = Task.detached {
            try first.reply(to: query, with: Data([0]))
            try second.reply(to: query, with: valid)
        }
        var options = NetDiscoveryOptions()
        options.bind = link.binding
        options.stopUdpOnFirstMatch = true
        options.udpProbes = zip([first.port, second.port, late.port], [0.0, 0.1, 0.8]).map { port, delay in
            .init(port: port, payload: query, target: .hostSweep("\(local)/32", maxHosts: 1),
                  interval: 0.1, startAfter: delay)
        }
        var stream = ALLBlue.discover(options, interactive: true) { device in
            if case .net(let detail) = device.detail { return detail.rawProbeResponse == valid }
            return false
        }.makeAsyncIterator()
        let match = try await stream.next()
        if case .net(let detail) = match?.detail {
            XCTAssertEqual(detail.port, second.port)
        } else {
            XCTFail("Missing accepted reply")
        }
        try await responder.value
        let completed = try await stream.next()
        XCTAssertNil(completed)
        var pollDescriptor = pollfd(fd: late.fd, events: Int16(POLLIN), revents: 0)
        XCTAssertEqual(try checked(poll(&pollDescriptor, 1, 850)), 0)
    }

    func testSharedHotspot() async throws {
        let env = ProcessInfo.processInfo.environment
        guard let tcpPort = UInt16(env["ALLBLUE_HOTSPOT_TCP_PORT"] ?? ""),
              let udpPort = UInt16(env["ALLBLUE_HOTSPOT_UDP_PORT"] ?? "") else {
            throw XCTSkip("requires scripts/test-hotspot-open.py")
        }
        let wifi = WifiHotspotConfig(ssid: .exact("Printer"))
        let tcp = try await ALLBlue.open(TcpEndpoint(host: local, port: tcpPort, wifi: wifi), interactive: true)
        defer { tcp.close() }
        let udp = try await ALLBlue.open(UdpEndpoint(remoteHost: local, remotePort: udpPort, wifi: wifi))
        defer { udp.close() }
        try await tcp.write(Data([84]))
        tcp.close()
        try await udp.write(Data([85]))
    }

    func testHotspotAndBindingConflict() async throws {
        let wifi = WifiHotspotConfig(ssid: .exact("Printer"))
        let bind = NetworkBinding(localIp: local)
        let endpoints: [ALLBlueEndpoint] = [
            .tcp(TcpEndpoint(host: local, port: 9100, bind: bind, wifi: wifi)),
            .udp(UdpEndpoint(remoteHost: local, remotePort: 9101, bind: bind, wifi: wifi))
        ]
        for endpoint in endpoints {
            do {
                let channel = try await ALLBlue.open(endpoint)
                channel.close()
                XCTFail("Expected conflicting Wi-Fi and explicit binding")
            } catch let error as ALLBlueError { XCTAssertEqual(error.code, .invalidArgument) }
        }
    }

    func testCancellationPrecedesRadioAccess() async throws {
        let token = WifiConnectCancellation()
        token.cancelConnect()
        do {
            let session = try await WifiHotspot.connect(.init(ssid: .exact("example"), timeout: 30), cancellation: token)
            try session.close()
            XCTFail("Expected cancelled association")
        } catch let error as ALLBlueError { XCTAssertEqual(error.code, .cancelled) }
    }

    func testWireStatusesAndUnsupportedJoin() async throws {
        for (status, code): (Int32, ALLBlueError.Code) in [(-11, .cancelled), (-4, .timeout), (-5, .disconnected)] {
            XCTAssertThrowsError(try check(allblue_status_t(rawValue: status))) {
                XCTAssertEqual(($0 as? ALLBlueError)?.code, code)
            }
        }
        XCTAssertEqual(WifiSecurity(rawValue: 3), .unsupported)
        do {
            _ = try await WifiHotspot.connect(.init(ssid: .exact("example"), security: .unsupported))
            XCTFail("Expected unsupported security")
        } catch let error as ALLBlueError { XCTAssertEqual(error.code, .unsupported) }
    }

    func testCancelledTaskJoiningHotspot() async throws {
        let task = Task {
            withUnsafeCurrentTask { $0?.cancel() }
            return try await WifiHotspot.connect(.init(ssid: .exact("example")))
        }
        do {
            _ = try await task.value
            XCTFail("Expected task cancellation")
        } catch is CancellationError {}
    }

    func testBoundedOpen() async throws {
        let peer = try Peer(stream, listening: false)
        let endpoint = TcpEndpoint(host: local, port: peer.port)
        do {
            _ = try await ALLBlue.open(endpoint, retry: OpenRetry(maxAttempts: 4, delay: 3, timeout: 0.1))
            XCTFail("Expected deadline")
        } catch let error as ALLBlueError { XCTAssertEqual(error.code, .timeout) }
        let retry = OpenRetry(maxAttempts: 30, delay: 0.025, timeout: 3)
        let opening = Task { try await ALLBlue.open(endpoint, retry: retry) }
        try await Task.sleep(nanoseconds: 100_000_000)
        try checked(listen(peer.fd, 1))
        let channel = try await opening.value
        defer { channel.close() }
        let client = try checked(accept(peer.fd, nil, nil))
        defer { _ = close(client) }
        try await channel.write(Data([42]))
        var byte: UInt8 = 0
        XCTAssertEqual(try checked(recv(client, &byte, 1, 0)), 1)
        XCTAssertEqual(byte, 42)
    }

    func testTcpDuplex() async throws {
        let peer = try Peer(stream)
        let channel = try await ALLBlue.open(TcpEndpoint(host: local, port: peer.port))
        defer { channel.close() }
        var addr = sockaddr_in()
        var len = socklen_t(MemoryLayout.size(ofValue: addr))
        let client = try withUnsafeMutablePointer(to: &addr) {
            try $0.withMemoryRebound(to: sockaddr.self, capacity: 1) { try checked(accept(peer.fd, $0, &len)) }
        }
        XCTAssertEqual(channel.netInfo?.localPort, UInt16(bigEndian: addr.sin_port))
        XCTAssertEqual(channel.netInfo?.localIp, local)
        XCTAssertEqual(channel.netInfo?.remotePort, peer.port)
        XCTAssertEqual(channel.netInfo?.remoteIp, local)
        defer { _ = close(client) }
        let payload = Data([1, 0, 3])
        try await channel.write(payload)
        var received = [UInt8](repeating: 0, count: payload.count)
        XCTAssertEqual(try checked(recv(client, &received, received.count, Int32(MSG_WAITALL))), payload.count)
        XCTAssertEqual(Data(received), payload)
        XCTAssertEqual(try checked(send(client, received, received.count, 0)), received.count)
        let reply = try await channel.readExact(length: payload.count, timeout: 3)
        XCTAssertEqual(reply, payload)

        let states = channel.watchState()
        let bytes = channel.watch()
        try checked(shutdown(client, Int32(SHUT_WR)))
        try await withThrowingTaskGroup(of: Void.self) { group in
            group.addTask {
                var terminalCount = 0
                for await state in states where state == .disconnected {
                    terminalCount += 1
                    XCTAssertEqual(channel.disconnectReason?.kind, .peerClosed)
                }
                XCTAssertEqual(terminalCount, 1)
                var watcher = bytes.makeAsyncIterator()
                let remaining = try await watcher.next()
                XCTAssertNil(remaining)
            }
            group.addTask {
                try await Task.sleep(nanoseconds: 4_000_000_000)
                throw SocketFailure(code: ETIMEDOUT)
            }
            defer { group.cancelAll() }
            _ = try await group.next()
        }
        channel.close()
        XCTAssertEqual(channel.disconnectReason?.kind, .peerClosed)
        XCTAssertEqual(channel.netInfo?.remotePort, peer.port)
    }

    func testUdpDatagrams() async throws {
        let peer = try Peer(datagram)
        let channel = try await ALLBlue.open(UdpEndpoint(remoteHost: local, remotePort: peer.port))
        defer { channel.close() }
        var packets = channel.watchPackets().makeAsyncIterator()
        let frames = [Data([0, 1, 2]), Data([4, 5])]
        for bytes in frames {
            try await channel.write(bytes)
            try peer.reply(to: bytes, with: bytes)
            let reply = try await channel.readExact(length: bytes.count, timeout: 3)
            XCTAssertEqual(reply, bytes)
        }
        channel.close()
        for bytes in frames {
            let frame = await packets.next()
            XCTAssertEqual(frame?.data, bytes)
            XCTAssertEqual(frame?.kind, .data)
            XCTAssertEqual(frame?.remoteIp, local)
            XCTAssertEqual(frame?.remotePort, peer.port)
            XCTAssertEqual(frame?.source, "\(local):\(peer.port)")
        }
    }

    func testUdpWriteReportPreservesAcceptedDatagramOnCancellation() async throws {
        let peer = try Peer(datagram)
        let channel = try await ALLBlue.open(UdpEndpoint(remoteHost: local, remotePort: peer.port))
        defer { channel.close() }
        let first = Data([1, 2, 3])
        let report = try await channel.writeReport(first) {
            do { try channel.cancelWrites() }
            catch { XCTFail("Cancel during submission failed: \(error)") }
        }
        XCTAssertEqual(report.outcome, .cancelled)
        XCTAssertEqual(report.error?.code, .cancelled)
        XCTAssertEqual(report.confirmedBytes, first.count)
        XCTAssertEqual(report.confirmation, .osAccepted)
        XCTAssertTrue(report.observesSubmission)
        try peer.reply(to: first, with: first)
        let echoedFirst = try await channel.readExact(length: first.count)
        XCTAssertEqual(echoedFirst, first)

        let second = Data([4, 5])
        let next = try await channel.writeReport(second)
        XCTAssertEqual(next.outcome, .success)
        XCTAssertEqual(next.confirmedBytes, second.count)
        try peer.reply(to: second, with: second)
        let echoedSecond = try await channel.readExact(length: second.count)
        XCTAssertEqual(echoedSecond, second)
    }

    func testTcpCandidate() async throws {
        let peer = try Peer(stream)
        var options = NetDiscoveryOptions()
        options.bind = NetworkBinding(localIp: local)
        options.tcpCandidates = [(local, peer.port)]
        XCTAssertFalse(try ALLBlue.isDiscovering(transport: .net))
        let states = ALLBlue.watchDiscoveryState(transport: .net)
        let device = try await first(ALLBlue.discover(options))
        let activity = Task {
            var values: [Bool] = []
            for try await value in states {
                values.append(value)
                if values.count == 3 { break }
            }
            return values
        }
        let deadline = Task {
            try await Task.sleep(nanoseconds: 4_000_000_000)
            activity.cancel()
        }
        defer { deadline.cancel() }
        let values = try await activity.value
        XCTAssertEqual(values, [false, true, false])
        guard case .tcp(let endpoint) = device.toEndpoint() else { return XCTFail("Expected TCP endpoint") }
        XCTAssertEqual(endpoint.host, local)
        XCTAssertEqual(endpoint.port, peer.port)
    }

    func testUdpProbe() async throws {
        let peer = try Peer(datagram)
        let query = Data([4, 0]), response = Data([2, 0, 1])
        var options = NetDiscoveryOptions()
        options.bind = NetworkBinding(localIp: local)
        options.udpProbes = [UdpProbeSpec(port: peer.port, payload: query, target: .unicast(local), interval: 1)]
        let scan = ALLBlue.discover(options)
        try peer.reply(to: query, with: response)
        let device = try await first(scan)
        guard case .net(let detail) = device.detail, case .udp(let endpoint) = device.toEndpoint()
            else { return XCTFail("Expected UDP endpoint") }
        XCTAssertEqual(detail.rawProbeResponse, response)
        XCTAssertEqual(endpoint.remotePort, peer.port)
    }
}
