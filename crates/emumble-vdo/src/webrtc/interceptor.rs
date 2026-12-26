//! Custom RTCP forwarder interceptor for PLI/FIR keyframe requests.

use std::collections::VecDeque;
use std::time::Instant;

use rtc::interceptor::{Attribute, Interceptor, Packet, StreamInfo, TaggedPacket};
use rtc::rtcp::Packet as RtcpPacket;
use rtc::rtcp::payload_feedbacks::full_intra_request::FullIntraRequest;
use rtc::rtcp::payload_feedbacks::picture_loss_indication::PictureLossIndication;
use rtc::sansio::Protocol;
use rtc::shared::error::Error as RtcError;

/// Slot where [`RtcpForwarderInterceptor`] is registered (after all default interceptors).
pub const RTCP_FORWARDER_SLOT: usize = 14_000;

/// Builder for [`RtcpForwarderInterceptor`].
#[derive(Debug, Default, Clone, Copy)]
pub struct RtcpForwarderBuilder;

impl RtcpForwarderBuilder {
    /// Creates a new [`RtcpForwarderBuilder`].
    pub fn new() -> Self {
        Self
    }

    /// Builds [`RtcpForwarderInterceptor`].
    pub fn build(self) -> RtcpForwarderInterceptor {
        RtcpForwarderInterceptor::default()
    }
}

/// Forwards inbound RTCP PLI and FIR keyframe requests to the application by attaching
/// [`Attribute::DeliverToApplication`], while letting other inbound RTCP stop at the terminus.
///
/// Must be registered last in `Registry` (after `register_default_interceptors`) so NACK,
/// TWCC, and report interceptors observe every inbound RTCP packet first.
#[derive(Default)]
pub struct RtcpForwarderInterceptor {
    read_queue: VecDeque<TaggedPacket>,
    write_queue: VecDeque<TaggedPacket>,
}

fn is_keyframe_request(packet: &dyn RtcpPacket) -> bool {
    let any = packet.as_any();
    any.is::<PictureLossIndication>() || any.is::<FullIntraRequest>()
}

impl Protocol<TaggedPacket, TaggedPacket, ()> for RtcpForwarderInterceptor {
    type Rout = TaggedPacket;
    type Wout = TaggedPacket;
    type Eout = ();
    type Error = RtcError;
    type Time = Instant;

    fn handle_read(&mut self, mut msg: TaggedPacket) -> Result<(), Self::Error> {
        if let Packet::Rtcp(packets) = &msg.message.packet {
            let requests: Vec<Box<dyn RtcpPacket>> = packets
                .iter()
                .filter(|pkt| is_keyframe_request(pkt.as_ref()))
                .cloned()
                .collect();
            if requests.is_empty() {
                return Ok(());
            }
            msg.message.packet = Packet::Rtcp(requests);
            msg.message.add(Attribute::DeliverToApplication);
        }
        self.read_queue.push_back(msg);
        Ok(())
    }

    fn poll_read(&mut self) -> Option<Self::Rout> {
        self.read_queue.pop_front()
    }

    fn handle_write(&mut self, msg: TaggedPacket) -> Result<(), Self::Error> {
        self.write_queue.push_back(msg);
        Ok(())
    }

    fn poll_write(&mut self) -> Option<Self::Wout> {
        self.write_queue.pop_front()
    }
}

impl Interceptor for RtcpForwarderInterceptor {
    fn bind_local_stream(&mut self, _info: &StreamInfo) {}
    fn unbind_local_stream(&mut self, _info: &StreamInfo) {}
    fn bind_remote_stream(&mut self, _info: &StreamInfo) {}
    fn unbind_remote_stream(&mut self, _info: &StreamInfo) {}
}

#[cfg(test)]
mod tests {
    use rtc::interceptor::{AttributedPacket, Registry, Slot};
    use rtc::peer_connection::configuration::interceptor_registry::register_default_interceptors;
    use rtc::peer_connection::configuration::media_engine::MediaEngine;
    use rtc::rtcp::receiver_report::ReceiverReport;
    use rtc::shared::TransportContext;

    use super::*;

    fn rtcp_packet(pkts: Vec<Box<dyn RtcpPacket>>) -> TaggedPacket {
        TaggedPacket {
            now: Instant::now(),
            transport: TransportContext::default(),
            message: AttributedPacket::new(Packet::Rtcp(pkts)),
        }
    }

    #[test]
    fn forwarder_sits_last_and_marks_only_pli_and_fir() {
        let mut media_engine = MediaEngine::default();
        let registry = register_default_interceptors(Registry::new(), &mut media_engine)
            .expect("register defaults")
            .with(
                Slot::from(RTCP_FORWARDER_SLOT),
                RtcpForwarderBuilder::new().build(),
            );
        let slots = registry.slots();
        let (_, last_name) = slots.last().expect("non-empty slots");
        assert_eq!(last_name, "RtcpForwarderInterceptor");

        let mut chain = registry.build();
        chain
            .handle_read(rtcp_packet(vec![Box::new(ReceiverReport::default())]))
            .unwrap();
        assert!(chain.poll_read().is_none());

        chain
            .handle_read(rtcp_packet(vec![
                Box::new(ReceiverReport::default()),
                Box::new(PictureLossIndication {
                    sender_ssrc: 1,
                    media_ssrc: 2,
                }),
                Box::new(FullIntraRequest::default()),
            ]))
            .unwrap();
        let out = chain.poll_read().expect("PLI/FIR forwarded");
        assert!(out.message.has(&Attribute::DeliverToApplication));
        match out.message.packet {
            Packet::Rtcp(list) => assert_eq!(list.len(), 2),
            _ => panic!("expected RTCP packet"),
        }
    }
}
