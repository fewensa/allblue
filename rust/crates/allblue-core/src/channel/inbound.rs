use super::ChannelShared;
use crate::{ConnectionState, DisconnectReason, Error, ErrorCode, InboundSink};
use std::sync::Weak;

impl super::Channel {
    pub fn active_watchers(&self) -> usize {
        self.shared().hub.active_watchers()
    }

    pub fn deferred_flow(&self) -> impl Fn(crate::FlowDecision) + Send + Sync + 'static {
        let shared = std::sync::Arc::downgrade(self.shared());
        let controller = self.shared().flow.current_controller();
        move |decision| {
            if let (Some(shared), Some(controller)) = (shared.upgrade(), &controller) {
                shared.flow.apply_deferred(controller, decision);
            }
        }
    }
}

pub(super) struct WeakChannelSink(pub(super) Weak<ChannelShared>);

impl InboundSink for WeakChannelSink {
    fn push_data(&self, bytes: &[u8]) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(bytes, Default::default());
        }
    }
    fn push_packet(&self, bytes: &[u8], source: crate::PacketSource) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(
                bytes,
                crate::PacketMetadata {
                    source: Some(source),
                    ..Default::default()
                },
            );
        }
    }
    fn push_datagram(&self, bytes: &[u8], remote: std::net::SocketAddr) {
        if let Some(shared) = self.0.upgrade() {
            shared.push_packet(
                bytes,
                crate::PacketMetadata {
                    remote: Some(remote),
                    ..Default::default()
                },
            );
        }
    }
    fn push_flow_control(&self, bytes: &[u8]) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.on_flow_frame(bytes);
            shared.hub.publish_packet(
                bytes,
                crate::PacketMetadata {
                    kind: crate::PacketKind::FlowControl,
                    ..Default::default()
                },
            );
        }
    }
    fn push_flow_packet(&self, bytes: &[u8], source: crate::PacketSource) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.on_flow_frame(bytes);
            shared.hub.publish_packet(
                bytes,
                crate::PacketMetadata {
                    kind: crate::PacketKind::FlowControl,
                    source: Some(source),
                    remote: None,
                },
            );
        }
    }
    fn notify_write_ready(&self) {
        if let Some(shared) = self.0.upgrade() {
            shared.flow.set_write_ready(true);
        }
    }
    fn notify_state_changed(&self, state: ConnectionState) {
        if let Some(shared) = self.0.upgrade() {
            shared.set_state(state);
        }
    }
    fn report_error(&self, err: Error) {
        if matches!(
            err.code(),
            ErrorCode::Io | ErrorCode::Disconnected | ErrorCode::Internal
        ) {
            self.disconnect(DisconnectReason::from_error(err));
        }
    }
    fn report_terminal_error(&self, err: Error) {
        if let Some(shared) = self.0.upgrade() {
            let _ = shared.disconnect(DisconnectReason::from_error(err.clone()), Some(err));
        }
    }

    fn disconnect(&self, reason: DisconnectReason) {
        if let Some(shared) = self.0.upgrade() {
            let _ = shared.disconnect(reason, None);
        }
    }
}
