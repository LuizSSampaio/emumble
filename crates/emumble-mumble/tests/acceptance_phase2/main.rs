//! Standalone black-box acceptance tests for Phase 2 `emumble-mumble` public APIs (Issues #3, #4, #5).

mod aes128;
mod harness;
mod issue3_client_certs;
mod issue3_tls_tofu_certs;
mod issue3_udp_ping;
mod issue4_chat_and_actions;
mod issue4_state_admin;
mod issue4_state_sync;
mod issue5_jitter_buffer;
mod issue5_voice_jitter;
mod mock_conn;
mod mock_server;
mod ocb2;
