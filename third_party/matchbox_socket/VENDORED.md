matchbox_socket 0.15.0 from crates.io, with two changes for the game's web build, which has wasm threads (atomics) on. Used by `crates/net`.

- `src/webrtc_socket/mod.rs`: `Messenger::HandshakeMeta` needs `Send` only off wasm. Upstream requires it everywhere, which holds only on single-threaded wasm; with atomics `JsValue` is not `Send`.
- `src/webrtc_socket/wasm.rs` (`PeerDataSender for RtcDataChannel`): each packet is copied into a fresh JS `Uint8Array` before sending. With atomics the packet lives in shared memory, and `RTCDataChannel.send` throws on a shared buffer, so upstream silently drops every message.
