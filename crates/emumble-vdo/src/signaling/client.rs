use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use futures_util::SinkExt;
use tokio::sync::{broadcast, mpsc, oneshot};
use tokio::task::JoinHandle;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message;

use super::state::{IntentRegistry, ReconnectPolicy};
use super::{
    ClientCmd, SessionOutcome, SignalingStream, connect_websocket, pump_session,
    send_bye_and_close, set_state,
};
use crate::protocol::{InboundSignalMessage, OutboundSignalMessage};
use crate::traits::{VdoError, VdoSignalingState};

const EVENT_CHANNEL_CAPACITY: usize = 256;

/// Events emitted by [`SignalingClient`] to coordinator and peer handlers.
#[derive(Debug, Clone)]
pub enum SignalingEvent {
    StateChanged(VdoSignalingState),
    Message(InboundSignalMessage),
    Disconnected { reason: String },
}

/// Async VDO.ninja routed `wss2` WebSocket signaling client with bounded reconnect backoff.
#[derive(Clone)]
pub struct SignalingClient {
    inner: Arc<Mutex<IntentRegistry>>,
    cmd_tx: mpsc::UnboundedSender<ClientCmd>,
    events_tx: broadcast::Sender<SignalingEvent>,
    task: Arc<Mutex<Option<JoinHandle<()>>>>,
}

impl SignalingClient {
    /// Connects to `url` with `timeout`, spawns the background I/O loop, and returns `(client, events)`.
    pub async fn connect(
        url: impl Into<String>,
        timeout: Duration,
        policy: ReconnectPolicy,
    ) -> Result<(Self, broadcast::Receiver<SignalingEvent>), VdoError> {
        let url = url.into();
        let (events_tx, events_rx) = broadcast::channel(EVENT_CHANNEL_CAPACITY);
        let _ = events_tx.send(SignalingEvent::StateChanged(VdoSignalingState::Connecting));

        let ws = connect_websocket(&url, timeout).await?;
        let inner = Arc::new(Mutex::new(IntentRegistry::default()));
        let generation = {
            let mut guard = inner.lock().unwrap_or_else(|e| e.into_inner());
            let gen_id = guard.begin_session();
            guard.state = VdoSignalingState::Connected;
            gen_id
        };
        let _ = events_tx.send(SignalingEvent::StateChanged(VdoSignalingState::Connected));

        let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
        let task = tokio::spawn(run_loop(LoopArgs {
            url,
            timeout,
            policy,
            generation,
            inner: Arc::clone(&inner),
            events_tx: events_tx.clone(),
            cmd_rx,
            ws,
        }));

        Ok((
            Self {
                inner,
                cmd_tx,
                events_tx,
                task: Arc::new(Mutex::new(Some(task))),
            },
            events_rx,
        ))
    }

    fn lock_intent(&self) -> MutexGuard<'_, IntentRegistry> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn state(&self) -> VdoSignalingState {
        self.lock_intent().state
    }

    pub fn subscribe_events(&self) -> broadcast::Receiver<SignalingEvent> {
        self.events_tx.subscribe()
    }

    pub fn send(&self, msg: OutboundSignalMessage) -> Result<(), VdoError> {
        self.cmd_tx
            .send(ClientCmd::Send(msg))
            .map_err(|_| VdoError::InvalidState {
                operation: "send",
                state: self.state(),
            })
    }

    pub fn join_room(
        &self,
        hashed_room: String,
        claim: bool,
        hashed_stream: Option<String>,
    ) -> Result<(), VdoError> {
        self.lock_intent()
            .set_room(hashed_room.clone(), claim, hashed_stream.clone());
        self.send(OutboundSignalMessage::JoinRoom {
            room_id: hashed_room,
            claim,
            stream_id: hashed_stream,
        })
    }

    pub fn clear_room_intent(&self) {
        self.lock_intent().clear_room();
    }

    pub fn seed_stream(&self, hashed_stream: String) -> Result<(), VdoError> {
        self.lock_intent().add_publish(hashed_stream.clone());
        self.send(OutboundSignalMessage::Seed {
            stream_id: hashed_stream,
        })
    }

    pub fn stop_seed(&self, hashed_stream: &str) {
        self.lock_intent().remove_publish(hashed_stream);
    }

    pub fn play_stream(&self, hashed_stream: String) -> Result<(), VdoError> {
        self.lock_intent().add_subscribe(hashed_stream.clone());
        self.send(OutboundSignalMessage::Play {
            stream_id: hashed_stream,
        })
    }

    pub fn stop_play(&self, hashed_stream: &str) {
        self.lock_intent().remove_subscribe(hashed_stream);
    }

    pub fn track_peer(&self, peer_uuid: String) {
        self.lock_intent().track_peer(peer_uuid);
    }

    pub fn untrack_peer(&self, peer_uuid: &str) {
        self.lock_intent().untrack_peer(peer_uuid);
    }

    /// Stops reconnect/replay intents, sends `bye` to known peers, and closes the WebSocket.
    pub async fn disconnect(&self) {
        {
            let mut guard = self.lock_intent();
            guard.bump_generation_and_stop();
            guard.state = VdoSignalingState::Disconnecting;
        }
        let _ = self.events_tx.send(SignalingEvent::StateChanged(
            VdoSignalingState::Disconnecting,
        ));

        let (ack_tx, ack_rx) = oneshot::channel();
        if self.cmd_tx.send(ClientCmd::Shutdown(ack_tx)).is_ok() {
            let _ = tokio::time::timeout(Duration::from_secs(2), ack_rx).await;
        }
        let handle = self.task.lock().unwrap_or_else(|e| e.into_inner()).take();
        if let Some(handle) = handle {
            let _ = handle.await;
        }
        set_state(
            &self.inner,
            &self.events_tx,
            VdoSignalingState::Disconnected,
        );
    }
}

struct LoopArgs {
    url: String,
    timeout: Duration,
    policy: ReconnectPolicy,
    generation: u64,
    inner: Arc<Mutex<IntentRegistry>>,
    events_tx: broadcast::Sender<SignalingEvent>,
    cmd_rx: mpsc::UnboundedReceiver<ClientCmd>,
    ws: WebSocketStream<SignalingStream>,
}

impl LoopArgs {
    fn is_active(&self) -> bool {
        self.inner
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .is_active(self.generation)
    }

    fn set_state(&self, state: VdoSignalingState) {
        set_state(&self.inner, &self.events_tx, state);
    }
}

async fn run_loop(mut args: LoopArgs) {
    let mut attempt = 0u32;
    loop {
        let reason = match pump_session(
            &mut args.ws,
            &mut args.cmd_rx,
            &args.inner,
            &args.events_tx,
            &mut attempt,
        )
        .await
        {
            SessionOutcome::Shutdown => return,
            SessionOutcome::Dropped(r) => r,
        };
        if !args.is_active() || !args.policy.can_retry(attempt) {
            args.set_state(VdoSignalingState::Disconnected);
            let _ = args.events_tx.send(SignalingEvent::Disconnected { reason });
            return;
        }
        args.set_state(VdoSignalingState::Reconnecting);
        let delay = args.policy.backoff_for_attempt(attempt);
        attempt = attempt.saturating_add(1);

        let sleep = tokio::time::sleep(delay);
        tokio::pin!(sleep);
        loop {
            tokio::select! {
                _ = &mut sleep => break,
                cmd = args.cmd_rx.recv() => match cmd {
                    Some(ClientCmd::Send(_)) => {}
                    Some(ClientCmd::Shutdown(ack)) => {
                        let _ = ack.send(());
                        args.set_state(VdoSignalingState::Disconnected);
                        return;
                    }
                    None => {
                        args.set_state(VdoSignalingState::Disconnected);
                        return;
                    }
                }
            }
        }
        if !args.is_active() {
            args.set_state(VdoSignalingState::Disconnected);
            return;
        }
        if let Ok(new_ws) = connect_websocket(&args.url, args.timeout).await {
            args.ws = new_ws;
            let replay = args
                .inner
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .replay_messages(args.generation);
            if !args.is_active() {
                send_bye_and_close(&mut args.ws, &args.inner).await;
                return;
            }
            args.set_state(VdoSignalingState::Connected);
            for msg in replay {
                if let Ok(json) = msg.to_json_string() {
                    let _ = args.ws.send(Message::Text(json.into())).await;
                }
            }
        }
    }
}
