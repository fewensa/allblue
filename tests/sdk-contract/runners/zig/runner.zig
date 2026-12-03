const std = @import("std");
const ab = @import("allblue");
const hid = @import("hid");
const c = @cImport(@cInclude("contract_peer.h"));
extern fn contract_missing_ff03_mode() i32;

const eql = std.mem.eql;
const limit = 4096;
const Status = enum(i32) { Ok = 0, InvalidArg = -1, NotFound = -2, Permission = -3, Timeout = -4, Disconnected = -5, PacketTooBig = -6, Unsupported = -7, Busy = -8, Io = -9, Internal = -10 };

fn check(ok: bool) !void {
    if (!ok) return error.AssertionFailed;
}

fn number(comptime T: type, arg: []const u8) !T {
    return std.fmt.parseInt(T, arg, 10);
}

fn decode(buf: []u8, text: []const u8) ![]const u8 {
    if (eql(u8, text, "-")) return buf[0..0];
    if (text.len / 2 > buf.len) return error.PayloadTooLarge;
    return std.fmt.hexToBytes(buf[0 .. text.len / 2], text);
}

fn compare(actual: []const u8, text: []const u8) !void {
    var buf: [limit]u8 = undefined;
    try check(eql(u8, actual, try decode(&buf, text)));
}

fn status(value: anytype, expected: []const u8) !void {
    const code: Status = if (value) |_| .Ok else |err| std.meta.stringToEnum(Status, @errorName(err)) orelse return err;
    try check(@intFromEnum(code) == try number(i32, expected));
}

const Op = enum {
    OPEN_CHANNEL,
    OPEN_CHANNEL_WITHOUT_FF03,
    OPEN_HID,
    WATCH_OPEN,
    WATCH_CLOSE,
    WATCH_STATE_OPEN,
    ASSERT_DISCONNECTED_EVENT,
    ASSERT_WATCH_NEXT,
    PEER_PUSH_RX,
    PEER_PUSH_FLOW,
    PEER_SCHEDULE_RX,
    PEER_SCHEDULE_FLOW,
    PEER_FLOW_AFTER_TX,
    PEER_READY,
    PEER_SCHEDULE_READY,
    SCHEDULE_DISCONNECT,
    SCHEDULE_CLOSE,
    PEER_TX_RULE,
    CLEAR_READ_BUFFER,
    ASSERT_TRY_READ,
    ASSERT_READ,
    ASSERT_READ_EXACT,
    ASSERT_READ_STATUS,
    ASSERT_EXACT_STATUS,
    ASSERT_WRITE,
    ASSERT_WRITE_ERROR,
    ASSERT_PACKET,
    ASSERT_TX_EMPTY,
    SET_CUSTOM_FLOW,
    UNSET_CUSTOM_FLOW,
    ASSERT_CLOSE,
    ASSERT_WIFI_BAND,
    ASSERT_NET_TRANSPORT,
    ASSERT_ELAPSED,
    HID_OUTPUT,
    ASSERT_OUTPUT,
    PEER_INPUT,
    ASSERT_INPUT,
    HID_SEND_FEATURE,
    ASSERT_FEATURE,
    ASSERT_FEATURE_STATUS,
    HID_WATCH,
    HID_CLEAR,
    ASSERT_HID_WATCH,
    ASSERT_INPUT_STATUS,
    HID_CLOSE,
};

const Inbox = struct {
    const Item = struct { id: u8, bytes: []u8 };
    const Queue = std.fifo.LinearFifo(Item, .Dynamic);
    queue: Queue = Queue.init(std.heap.page_allocator),
    mutex: std.Thread.Mutex = .{},

    fn push(self: *Inbox, bytes: []const u8) void {
        self.report(0, bytes);
    }

    fn report(self: *Inbox, id: u8, bytes: []const u8) void {
        self.mutex.lock();
        defer self.mutex.unlock();
        const copy = std.heap.page_allocator.dupe(u8, bytes) catch @panic("out of memory");
        self.queue.writeItem(.{ .id = id, .bytes = copy }) catch @panic("out of memory");
    }

    fn take(self: *Inbox, id: u8, hex: []const u8) !void {
        self.mutex.lock();
        defer self.mutex.unlock();
        const item = self.queue.readItem() orelse return error.MissingEvent;
        defer std.heap.page_allocator.free(item.bytes);
        try check(item.id == id);
        try compare(item.bytes, hex);
    }

    fn deinit(self: *Inbox) void {
        while (self.queue.readItem()) |item| std.heap.page_allocator.free(item.bytes);
        self.queue.deinit();
    }
};

const Fixture = struct {
    peer: ?*c.Peer = null,
    channel: ?ab.Channel = null,
    device: ?hid.ALLBlueHidDevice = null,
    closer: ?std.Thread = null,
    watches: [8]?ab.WatchSubscription = @splat(null),
    inbox: [8]Inbox = @splat(.{}),
    state_watch: ?ab.WatchSubscription = null,
    hid_watch: ?hid.HidWatchSubscription = null,
    disconnected: std.atomic.Value(bool) = std.atomic.Value(bool).init(false),
    elapsed: u64 = 0,

    fn finish(self: *Fixture) void {
        if (self.closer) |t| t.join();
        if (self.peer) |p| {
            c.contract_join(p);
            for (&self.watches) |*watch| if (watch.*) |*w| w.cancel();
            if (self.state_watch) |*s| s.cancel();
            if (self.hid_watch) |*w| w.cancel();
            if (self.device) |*d| d.close();
            if (self.channel) |*ch| ch.close();
            c.contract_free(p);
            for (&self.inbox) |*inbox| inbox.deinit();
        }
    }

    fn onState(self: *Fixture, state: ab.ConnectionState) void {
        if (state == .disconnected) self.disconnected.store(true, .release);
    }

    fn parse(_: *Fixture, bytes: []const u8) ab.FlowDecision {
        return .{ .credit_delta = if (bytes.len > 0) bytes[0] else 0, .new_mtu = if (bytes.len >= 3) std.mem.readInt(u16, bytes[1..3], .little) else null };
    }

    fn closeLater(self: *Fixture, delay: u64) void {
        std.Thread.sleep(delay * std.time.ns_per_ms);
        self.channel.?.close();
    }

    fn execute(self: *Fixture, op: Op, args: []const []const u8) !void {
        const p = self.peer;
        var buf: [limit]u8 = undefined;
        var n: usize = 0;
        var id: u8 = 0;
        switch (op) {
            .OPEN_CHANNEL, .OPEN_CHANNEL_WITHOUT_FF03 => {
                var raw: ?*c.allblue_channel_t = null;
                var mode = try number(i32, args[1]);
                if (op == .OPEN_CHANNEL_WITHOUT_FF03) {
                    try check(mode == @intFromEnum(ab.WriteMode.ivt_ff03));
                    mode = contract_missing_ff03_mode();
                }
                try check(c.allblue_contract_peer_open(try number(usize, args[0]), mode, try number(usize, args[2]), &self.peer, &raw) == 0);
                self.channel = .{ .raw = @ptrCast(raw.?) };
            },
            .OPEN_HID => {
                self.peer = c.contract_new(0);
                var raw: ?*c.allblue_hid_device_t = null;
                const table = c.contract_hid_table(self.peer, try number(i32, args[0]));
                try check(c.allblue_hid_open_custom(&table, &raw) == 0);
                self.device = .{ .raw = @ptrCast(raw.?) };
            },
            .WATCH_OPEN, .WATCH_CLOSE, .ASSERT_WATCH_NEXT => {
                const i = try number(usize, args[0]);
                switch (op) {
                    .WATCH_OPEN => self.watches[i] = try self.channel.?.watch(&self.inbox[i], Inbox.push),
                    .WATCH_CLOSE => {
                        self.watches[i].?.cancel();
                        self.watches[i] = null;
                    },
                    .ASSERT_WATCH_NEXT => try self.inbox[i].take(0, args[1]),
                    else => unreachable,
                }
            },
            .WATCH_STATE_OPEN => self.state_watch = try self.channel.?.watchState(self, onState),
            .ASSERT_DISCONNECTED_EVENT => {
                c.contract_join(p);
                try check(self.disconnected.load(.acquire));
            },
            .PEER_PUSH_RX, .PEER_PUSH_FLOW => {
                const b = try decode(&buf, args[0]);
                if (op == .PEER_PUSH_RX) c.allblue_contract_peer_push_rx(p, b.ptr, b.len) else c.allblue_contract_peer_push_flow(p, b.ptr, b.len);
            },
            .PEER_SCHEDULE_RX, .PEER_SCHEDULE_FLOW, .PEER_FLOW_AFTER_TX => {
                const i = try number(i32, args[0]);
                const b = try decode(&buf, args[1]);
                switch (op) {
                    .PEER_SCHEDULE_RX => c.allblue_contract_peer_schedule_rx(p, i, b.ptr, b.len),
                    .PEER_SCHEDULE_FLOW => c.allblue_contract_peer_schedule_flow(p, i, b.ptr, b.len),
                    .PEER_FLOW_AFTER_TX => c.contract_flow_after_tx(p, i, b.ptr, b.len),
                    else => unreachable,
                }
            },
            .PEER_READY => c.allblue_contract_peer_set_write_ready(p, try number(i32, args[0])),
            .PEER_SCHEDULE_READY => c.allblue_contract_peer_schedule_write_ready(p, try number(i32, args[0])),
            .SCHEDULE_DISCONNECT => c.allblue_contract_peer_schedule_disconnect(p, try number(i32, args[0])),
            .SCHEDULE_CLOSE => self.closer = try std.Thread.spawn(.{}, closeLater, .{ self, try number(u64, args[0]) }),
            .PEER_TX_RULE => c.allblue_contract_peer_set_tx_rule(p, try number(i32, args[0]), try number(i32, args[1]), 0),
            .CLEAR_READ_BUFFER => try self.channel.?.clearReadBuffer(),
            .ASSERT_TRY_READ => try compare(buf[0..try self.channel.?.tryRead(buf[0..try number(usize, args[0])])], args[1]),
            .ASSERT_READ, .ASSERT_READ_EXACT, .ASSERT_READ_STATUS, .ASSERT_EXACT_STATUS => {
                const b = buf[0..try number(usize, args[0])];
                const ms = try number(u32, args[1]);
                switch (op) {
                    .ASSERT_READ => {
                        self.channel.?.read_timeout_ms = ms;
                        try compare(b[0..try self.channel.?.reader().read(b)], args[2]);
                    },
                    .ASSERT_READ_EXACT => {
                        try self.channel.?.readExact(b, ms);
                        try compare(b, args[2]);
                    },
                    .ASSERT_READ_STATUS => try status(self.channel.?.read(b, ms), args[2]),
                    .ASSERT_EXACT_STATUS => try status(self.channel.?.readExact(b, ms), args[2]),
                    else => unreachable,
                }
            },
            .ASSERT_WRITE, .ASSERT_WRITE_ERROR => {
                const bytes = try decode(&buf, args[0]);
                const result = self.channel.?.writer().write(bytes);
                try status(result, args[args.len - 1]);
                if (result) |written| try check(written == bytes.len) else |_| {}
                if (op == .ASSERT_WRITE_ERROR) {
                    if (result) |_| return error.ExpectedError else |err| try check(eql(u8, @errorName(err), args[1]));
                    try check(ab.lastErrorMessage().len > 0);
                }
            },
            .ASSERT_PACKET, .ASSERT_TX_EMPTY => {
                const rc = c.allblue_contract_peer_pop_tx_packet(p, &buf, buf.len, &n);
                if (op == .ASSERT_PACKET) {
                    try check(rc == 0);
                    try compare(buf[0..n], args[0]);
                } else try check(rc == -4);
            },
            .SET_CUSTOM_FLOW => {
                const config = ab.CustomFlowConfig.init(self, try number(u32, args[0]), try number(u32, args[1]), parse);
                try self.channel.?.setCustomFlow(&config);
            },
            .UNSET_CUSTOM_FLOW => try self.channel.?.setCustomFlow(null),
            .ASSERT_CLOSE => {
                self.channel.?.close();
            },
            .ASSERT_WIFI_BAND => {
                const band = ab.WifiBand.fromFrequencyMhz(try number(u32, args[0]));
                const names = [_][]const u8{ "unknown", "2.4ghz", "5ghz", "6ghz" };
                try check(std.mem.eql(u8, names[@intFromEnum(band)], args[1]));
            },
            .ASSERT_NET_TRANSPORT => try check(@intFromEnum(ab.Transport.net) == try number(i32, args[0])),
            .ASSERT_ELAPSED => try check(self.elapsed >= try number(u64, args[0]) * std.time.ns_per_ms and
                self.elapsed < try number(u64, args[1]) * std.time.ns_per_ms),
            .HID_OUTPUT, .HID_SEND_FEATURE, .PEER_INPUT => {
                id = try number(u8, args[0]);
                const b = try decode(&buf, args[1]);
                switch (op) {
                    .HID_OUTPUT => try check(try self.device.?.writeOutputReport(id, b) == b.len),
                    .HID_SEND_FEATURE => try self.device.?.sendFeatureReport(id, b),
                    .PEER_INPUT => c.allblue_contract_hid_peer_push_input(p, id, b.ptr, b.len),
                    else => unreachable,
                }
            },
            .ASSERT_OUTPUT => {
                try check(c.allblue_contract_hid_peer_pop_output(p, &id, &buf, buf.len, &n) == 0);
                try check(id == try number(u8, args[0]));
                try compare(buf[0..n], args[1]);
            },
            .ASSERT_INPUT, .ASSERT_INPUT_STATUS => {
                const b = buf[0..try number(usize, args[0])];
                const result = self.device.?.readInputReport(b, if (op == .ASSERT_INPUT) 1000 else try number(i64, args[1]));
                if (op == .ASSERT_INPUT_STATUS) try status(result, args[2]) else {
                    const report = try result;
                    try check(report.report_id == try number(u8, args[1]));
                    try compare(b[0..report.len], args[2]);
                }
            },
            .ASSERT_FEATURE, .ASSERT_FEATURE_STATUS => {
                const result = self.device.?.getFeatureReport(try number(u8, args[0]), &buf);
                if (op == .ASSERT_FEATURE_STATUS) try status(result, args[1]) else try compare(buf[0..try result], args[1]);
            },
            .HID_WATCH => self.hid_watch = try self.device.?.watchInputReports(&self.inbox[0], Inbox.report),
            .HID_CLEAR => try self.device.?.clearReadBuffer(),
            .ASSERT_HID_WATCH => {
                try self.inbox[0].take(try number(u8, args[0]), args[1]);
            },
            .HID_CLOSE => {
                self.device.?.close();
            },
        }
    }
};

pub fn main() !void {
    const alloc = std.heap.page_allocator;
    const argv = try std.process.argsAlloc(alloc);
    defer std.process.argsFree(alloc, argv);
    if (argv.len != 3) return error.InvalidArguments;
    const text = try std.fs.cwd().readFileAlloc(alloc, argv[2], 16 * 1024 * 1024);
    defer alloc.free(text);
    var lines = std.mem.tokenizeAny(u8, text, "\r\n");
    var name: ?[]const u8 = null;
    var assertions: usize = 0;
    var fixture: Fixture = .{};
    while (lines.next()) |line| {
        var words = std.mem.tokenizeScalar(u8, line, ' ');
        const op = words.next() orelse return error.EmptyLine;
        if (eql(u8, op, "CASE")) {
            try check(name == null);
            name = words.next() orelse return error.MissingCase;
            assertions = 0;
            fixture = .{};
        } else if (eql(u8, op, "END_CASE")) {
            fixture.finish();
            try std.io.getStdOut().writer().print("CONTRACT_PASS {s} {s} {d}\n", .{ argv[1], name orelse return error.MissingCase, assertions });
            name = null;
        } else {
            var args: [3][]const u8 = undefined;
            var count: usize = 0;
            while (words.next()) |arg| {
                if (count == args.len) return error.TooManyArguments;
                args[count] = arg;
                count += 1;
            }
            var timer = try std.time.Timer.start();
            fixture.execute(std.meta.stringToEnum(Op, op) orelse return error.UnknownOperation, args[0..count]) catch |err| {
                std.log.err("{s}: {s}: {s}", .{ name orelse return error.MissingCase, line, @errorName(err) });
                return err;
            };
            fixture.elapsed = timer.read();
            if (std.mem.startsWith(u8, op, "ASSERT_")) assertions += 1;
        }
    }
    try check(name == null);
}
