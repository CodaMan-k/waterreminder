use crate::settings::SoundType;
use objc2::rc::Retained;
use objc2::AnyThread;
use objc2_app_kit::NSSound;
use objc2_foundation::NSData;
use std::cell::RefCell;

static DROP_WAV: &[u8] = include_bytes!("../assets/sounds/drop.wav");
static CHIME_WAV: &[u8] = include_bytes!("../assets/sounds/chime.wav");
static GENTLE_WAV: &[u8] = include_bytes!("../assets/sounds/gentle.wav");

pub struct SoundPlayer {
    active_sound: RefCell<Option<Retained<NSSound>>>,
}

impl SoundPlayer {
    pub fn new() -> Self {
        Self {
            active_sound: RefCell::new(None),
        }
    }

    pub fn play(&self, sound_type: SoundType, volume: f32) {
        let bytes = match sound_type {
            SoundType::None => return,
            SoundType::Drop => DROP_WAV,
            SoundType::Chime => CHIME_WAV,
            SoundType::Gentle => GENTLE_WAV,
        };
        if let Some(prev) = self.active_sound.borrow().as_ref() {
            prev.stop();
        }
        let data = NSData::with_bytes(bytes);
        if let Some(sound) = NSSound::initWithData(NSSound::alloc(), &data) {
            sound.setVolume(volume.clamp(0.0, 1.0));
            sound.play();
            *self.active_sound.borrow_mut() = Some(sound);
        }
    }
}
