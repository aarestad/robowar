//! Sound playback. Each sound cuts off the one playing, as RoboWar 5's
//! `sndPlaySound` with `SND_ASYNC` did. Without the `audio` feature, or
//! without a sound device, nothing plays.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use crate::arena::sound::Stock;

/// A sound's `.wav` file contents.
pub type Wav = Arc<[u8]>;

#[derive(Default)]
struct Audio {
    #[cfg(feature = "audio")]
    device: Device,
    /// The stock sounds, loaded when first played.
    stock: HashMap<Stock, Option<Wav>>,
}

#[cfg(feature = "audio")]
#[derive(Default)]
enum Device {
    #[default]
    Unopened,
    /// Opening the sound device failed: stay quiet.
    Missing,
    Open {
        sink: rodio::MixerDeviceSink,
        /// The sound playing. Dropping it stops it.
        playing: Option<rodio::Player>,
    },
}

thread_local! {
    static AUDIO: RefCell<Audio> = RefCell::new(Audio::default());
}

/// Plays a `.wav` file's contents, stopping any sound already playing.
pub fn play(wav: Wav) {
    AUDIO.with_borrow_mut(|audio| audio.play(wav));
}

/// Stops the sound playing, if any.
pub fn stop() {
    #[cfg(feature = "audio")]
    AUDIO.with_borrow_mut(|audio| {
        if let Device::Open { playing, .. } = &mut audio.device {
            *playing = None;
        }
    });
}

/// Plays one of the stock sounds from `dir` (`resources/sounds`).
pub fn play_stock(dir: &Path, stock: Stock) {
    let wav = AUDIO.with_borrow_mut(|audio| {
        audio
            .stock
            .entry(stock)
            .or_insert_with(|| match std::fs::read(dir.join(stock.file_name())) {
                Ok(bytes) => Some(bytes.into()),
                Err(e) => {
                    log::warn!("Can't read the sound {}: {e}", stock.file_name());
                    None
                }
            })
            .clone()
    });
    if let Some(wav) = wav {
        play(wav);
    }
}

/// Whether `bytes` is a `.wav` file this program can play.
pub fn is_playable(bytes: &[u8]) -> bool {
    #[cfg(feature = "audio")]
    {
        let wav: Wav = bytes.into();
        rodio::Decoder::new(std::io::Cursor::new(wav)).is_ok()
    }
    #[cfg(not(feature = "audio"))]
    {
        bytes.len() > 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE"
    }
}

/// How long a PCM `.wav` file plays, in seconds, from its header.
pub fn seconds(bytes: &[u8]) -> Option<f64> {
    if bytes.len() < 12 || !bytes.starts_with(b"RIFF") || &bytes[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |i: usize| Some(u16::from_le_bytes(bytes.get(i..i + 2)?.try_into().ok()?));
    let u32_at = |i: usize| Some(u32::from_le_bytes(bytes.get(i..i + 4)?.try_into().ok()?));
    let (mut i, mut bytes_per_second, mut data) = (12, None, None);
    while i + 8 <= bytes.len() {
        let size = u32_at(i + 4)? as usize;
        match &bytes[i..i + 4] {
            b"fmt " => {
                let rate = u32_at(i + 12)?;
                let block = u32::from(u16_at(i + 20)?);
                bytes_per_second = Some(f64::from(rate * block));
            }
            // A short file's data runs to its end.
            b"data" => data = Some(size.min(bytes.len() - i - 8)),
            _ => {}
        }
        i += 8 + size + (size & 1);
    }
    let rate = bytes_per_second.filter(|&r| r > 0.0)?;
    Some(data? as f64 / rate)
}

impl Audio {
    #[cfg(feature = "audio")]
    fn play(&mut self, wav: Wav) {
        if matches!(self.device, Device::Unopened) {
            self.device = match rodio::DeviceSinkBuilder::open_default_sink() {
                Ok(mut sink) => {
                    sink.log_on_drop(false);
                    Device::Open {
                        sink,
                        playing: None,
                    }
                }
                Err(e) => {
                    log::warn!("No sound: can't open the sound device: {e}");
                    Device::Missing
                }
            };
        }
        let Device::Open { sink, playing } = &mut self.device else {
            return;
        };
        match rodio::Decoder::new(std::io::Cursor::new(wav)) {
            Ok(source) => {
                let player = rodio::Player::connect_new(sink.mixer());
                player.append(source);
                // The old player drops here, which stops its sound.
                *playing = Some(player);
            }
            Err(e) => log::warn!("Can't play a sound: {e}"),
        }
    }

    #[cfg(not(feature = "audio"))]
    fn play(&mut self, _wav: Wav) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stock_and_sample_sounds_are_playable() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources");
        for s in Stock::ALL {
            let bytes = std::fs::read(root.join("sounds").join(s.file_name())).unwrap();
            assert!(is_playable(&bytes), "{}", s.file_name());
        }
        let robot = crate::arena::read_robot_file(&root.join("robots/5 drop 5.RWR")).unwrap();
        assert!(robot.sounds.iter().flatten().all(|s| is_playable(s)));
        assert!(!is_playable(b"not a sound"));
    }

    #[test]
    fn a_wavs_length_comes_from_its_header() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("resources/sounds");
        // 4716 bytes: 44 of header, the rest 8-bit mono at 11127 Hz.
        let death = std::fs::read(root.join("Death.wav")).unwrap();
        let s = seconds(&death).unwrap();
        assert!((0.40..0.43).contains(&s), "{s}");
        assert_eq!(seconds(b"RIFF"), None);
    }
}
