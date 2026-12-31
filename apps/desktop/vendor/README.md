# Changed copies of other people's code

`libwebrtc` 0.5.2 and `webrtc-sys` 0.4.2 are the Rust binding to WebRTC from the [LiveKit Rust SDK](https://github.com/livekit/rust-sdks), and `livekit` 0.15.0 is its client for LiveKit servers, which calls of three or more use. They are as published on crates.io, under the Apache License 2.0 ([LICENSE](LICENSE), and [NOTICE.md](webrtc-sys/NOTICE.md) for what is inside them). `[patch.crates-io]` in [Cargo.toml](../Cargo.toml) puts them in the place of the published ones. WebRTC itself is not here: the build script downloads the same prebuilt library as before.

## What is different

Every change has a comment that begins with `Vibe:` where it is declared.

| What                                 | Where                                                                                                                                                                  | Why                                                                                                                                                                                                                         |
| ------------------------------------ | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------- | --------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `set_volume`                         | `audio_track.{rs,h,cpp}` in `webrtc-sys`, `src/{,native/}audio_track.rs` in `libwebrtc`                                                                                | The film has a volume of its own. WebRTC can scale a received track before it mixes it, which the binding does not offer. Playing the film outside WebRTC instead would take it away from the echo cancellation of the call |
| Voice filter                         | `peer_connection_factory.{rs,h,cpp}` in `webrtc-sys`, `src/{,native/}peer_connection_factory.rs` in `libwebrtc`                                                        | Noise reduction like the web app's. A factory can be made with a filter that gets the microphone's sound after echo cancellation, which is the place that WebRTC has for this                                               |
| `noise_suppression`                  | `create_device_audio_track` in the same files                                                                                                                          | WebRTC's own noise filter can be left out for a track while the better one is on. Two in a row harm voices                                                                                                                  |
| `play_through`                       | `adm_proxy.{h,cpp}`, `audio_device_controller.{h,cpp,rs}` in `webrtc-sys`, `src/{,native/}peer_connection_factory.rs` in `libwebrtc`                                   | Another output device while something plays, in one step, and whether it opens. The binding can only stop everything for that, and WebRTC never tries again after a device that did not open                                |
| `set_playout_pulled`, `pull_playout` | `synthetic_audio_device.{h,cpp}`, `adm_proxy.{h,cpp}`, `audio_device_controller.{h,cpp,rs}` in `webrtc-sys`, `src/{,native/}peer_connection_factory.rs` in `libwebrtc` | On Windows, WebRTC cannot open speakers with more than two channels or at an unusual rate. The app opens them by itself and takes what WebRTC mixed, after echo cancellation has heard it                                   |
| `deliver_recording`                  | `adm_proxy.{h,cpp}`, `audio_device_controller.{h,cpp,rs}` in `webrtc-sys`, `src/{,native/}peer_connection_factory.rs` in `libwebrtc`                                   | For tests: sound takes the way of a microphone's through the whole processing, without a device                                                                                                                             |
| `set_minimum_delay`                  | `src/{,native/}rtp_receiver.rs` in `libwebrtc`                                                                                                                         | A voice waits longer before it is played while the network is uneven, as in the web app. `webrtc-sys` had this already, without a way to it                                                                                 |
| `RoomOptions::runtime`               | `src/{room/mod,room/e2ee/manager,room/participant/local_participant,rtc_engine/{mod,lk_runtime,rtc_session}}.rs` in `livekit`                                          | A room uses the app's own WebRTC engine (`LkRuntime::with_factory`). The published one makes a second engine for itself, and voices that it plays are unknown to the echo cancellation of the first                         |
| `with_runtime`, `transceiver`        | `src/room/track/{local_audio,local_video,remote_audio}_track.rs` in `livekit`                                                                                          | Tracks that the app made already can be sent, another device needs no new publication, and late voices can wait as they do in a direct connection                                                                           |
| Early messages of a data channel     | `src/native/data_channel.rs` in `libwebrtc`                                                                                                                            | A channel can deliver before anybody had the chance to listen. The published one drops these messages; here they wait, up to 64 of them. The first word about photos is one                                                 |

Left out, because nothing here uses them: the parts for Linux (`src/{jetson,lazy_load_deps_for,nvidia,vaapi}`), for the web (`libwebrtc/src/web`), tests, examples, change logs and the build files of WebRTC itself.

To see every difference:

```bash
for crate in libwebrtc-0.5.2 webrtc-sys-0.4.2 livekit-0.15.0; do
  diff -ru ~/.cargo/registry/src/*/$crate apps/desktop/vendor/${crate%-*} | grep -v "^Only in"
done
```

The published copies are in the registry's folder after `cargo fetch` in a workspace without the patch.

## Updating

Copy the new sources over these, apply the differences again, and run `pnpm check:desktop`. `vibe-media/tests/readings.rs` fails when the volume does nothing, `microphones.rs` when the voice filter does nothing or runs twice, and `group.rs` (with a LiveKit server installed) when calls do not use the app's engine or are heard twice. If the binding offers the same by itself one day, remove the copy and the patch.
