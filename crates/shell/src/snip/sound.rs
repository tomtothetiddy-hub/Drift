//! A short mechanical shutter click, synthesized locally as mono PCM.
use std::sync::OnceLock;
use windows::core::PCWSTR;
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT};

fn shutter() -> Vec<u8> {
    const RATE: u32 = 44100;
    const LEN: u32 = RATE / 5;
    let mut wav = Vec::with_capacity((44 + LEN * 2) as usize);
    wav.extend(b"RIFF");
    wav.extend((36 + LEN * 2).to_le_bytes());
    wav.extend(b"WAVEfmt ");
    wav.extend(16u32.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(1u16.to_le_bytes());
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(2u16.to_le_bytes());
    wav.extend(16u16.to_le_bytes());
    wav.extend(b"data");
    wav.extend((2 * LEN).to_le_bytes());
    let mut seed = 401u32;
    let mut low = 0.;
    for i in 0..LEN {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let noise = seed as f32 / (u32::MAX as f32) * 2. - 1.;
        low += 0.29 * (noise - low);
        let t = i as f32 / RATE as f32;
        let mut value = 0.;
        for (start, gain, hz) in [(0., 0.62, 1120.), (0.012, 0.26, 690.), (0.062, 0.49, 810.), (0.072, 0.19, 430.)] {
            let u = t - start;
            if u >= 0. {
                let contact = (noise - low) * (-210. * u).exp() + low * (-65. * u).exp();
                let body = (u * std::f32::consts::TAU * hz).sin() * (-105. * u).exp();
                value += gain * (contact + body * 0.45);
            }
        }
        wav.extend(((value * 22000.) as i16).to_le_bytes());
    }
    wav
}

pub(super) fn play() -> bool {
    // PlaySound retains the buffer across the asynchronous call.
    static WAVE: OnceLock<Vec<u8>> = OnceLock::new();
    let sound = WAVE.get_or_init(shutter);
    unsafe { PlaySoundW(PCWSTR(sound.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT).as_bool() }
}

#[cfg(test)]
#[test]
fn shutter_is_a_short_nonempty_wave() {
    let bytes = shutter();
    assert_eq!(&bytes[..4], b"RIFF");
    assert_eq!(u32::from_le_bytes(bytes[40..44].try_into().unwrap()) as usize, bytes.len() - 44);
    assert!(bytes[44..].iter().any(|&b| b != 0));
}
