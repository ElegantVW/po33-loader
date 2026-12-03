use std::path::Path;

use crate::kit::{Clip, Pack, RATE};
use crate::play::{decode_channels, resample_interleaved};

const SLICES: usize = 136;
const NATIVE_RATE: u32 = 23_438;

#[repr(C)]
#[derive(Clone, Copy)]
struct KnockSlice {
    pcm: *mut f32,
    frames: usize,
}

unsafe extern "C" {
    fn knock_backup_decode(stereo: *const f32, frames: usize, rate: u32, out: *mut KnockSlice) -> i32;
    fn knock_backup_free(slices: *mut KnockSlice, count: usize);
    #[cfg(test)]
    fn knock_backup_self_test() -> i32;
}

pub struct Opened {
    pub pack: Pack,
    pub left_out: usize,
}

/// The pads a backup carries. Selectors 0–7 are melodic. Selectors 8–135 are eight drum slots.
pub fn open_backup(path: &Path) -> Result<Opened, String> {
    let (pcm, rate, channels) = decode_channels(path)?;
    if channels != 2 || rate < 32_000 {
        return Err("This file is not a Pocket Operator backup.".into());
    }
    let frames = pcm.len() / 2;
    let mut slices = [KnockSlice {
        pcm: std::ptr::null_mut(),
        frames: 0,
    }; SLICES];
    let ok = unsafe { knock_backup_decode(pcm.as_ptr(), frames, rate, slices.as_mut_ptr()) };
    if ok != 1 {
        unsafe { knock_backup_free(slices.as_mut_ptr(), SLICES) };
        return Err("This file is not a Pocket Operator backup.".into());
    }
    let mut pack = Pack::new();
    let mut left_out = 0usize;
    for index in 0..SLICES {
        let slice = &slices[index];
        if slice.pcm.is_null() || slice.frames == 0 {
            continue;
        }
        let mono = unsafe { std::slice::from_raw_parts(slice.pcm, slice.frames) };
        let clip = match clip_from_native(mono, index) {
            Ok(clip) => clip,
            Err(_) => {
                left_out += 1;
                continue;
            }
        };
        let placed = if index < 8 {
            pack.try_place_melodic(index, clip)
        } else {
            let drum = (index - 8) / 16;
            let hit = (index - 8) % 16;
            pack.try_place_hit(drum, hit, clip)
        };
        if placed.is_err() {
            left_out += 1;
        }
    }
    unsafe { knock_backup_free(slices.as_mut_ptr(), SLICES) };
    if pack.is_empty() && left_out > 0 {
        return Err("The slices did not fit in 40 seconds.".into());
    }
    Ok(Opened { pack, left_out })
}

fn clip_from_native(mono: &[f32], index: usize) -> Result<Clip, String> {
    let mut stereo = Vec::with_capacity(mono.len() * 2);
    for sample in mono {
        stereo.push(*sample);
        stereo.push(*sample);
    }
    let pcm = resample_interleaved(&stereo, 2, NATIVE_RATE, RATE)?;
    let name = if index < 8 {
        format!("sound {}", index + 1)
    } else {
        format!("hit {}", (index - 8) % 16 + 1)
    };
    Ok(Clip { name, pcm })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_generated_backup_round_trips_the_first_pad() {
        assert_eq!(unsafe { knock_backup_self_test() }, 1);
    }
}
