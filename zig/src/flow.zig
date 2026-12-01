const c = @import("c.zig").abi;

pub const FlowDecision = struct {
    credit_delta: i32 = 0,
    new_mtu: ?u16 = null,
};

pub const CustomFlowConfig = struct {
    raw: c.allblue_custom_flow_t,

    pub fn init(ctx: anytype, initial_credits: u32, initial_mtu: u32, comptime parse_fn: fn (@TypeOf(ctx), []const u8) FlowDecision) CustomFlowConfig {
        const Callback = struct {
            fn parse(bytes: [*c]const u8, len: usize, credits: [*c]i32, mtu: [*c]i32, user: ?*anyopaque) callconv(.c) void {
                const decision = parse_fn(@ptrCast(@alignCast(user)), bytes[0..len]);
                credits.* = decision.credit_delta;
                mtu.* = decision.new_mtu orelse 0;
            }
        };
        return .{ .raw = .{
            .struct_size = @sizeOf(c.allblue_custom_flow_t),
            .initial_credits = initial_credits,
            .initial_mtu = initial_mtu,
            .user_data = @constCast(ctx),
            .parse_fn = Callback.parse,
        } };
    }
};
