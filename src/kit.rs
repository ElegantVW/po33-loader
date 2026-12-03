use std::path::Path;

use crate::play::{decode_channels, resample_interleaved};

/// PO-33 recording memory, from the official guide. The unit does not publish a byte size.
pub const MEMORY_SECONDS: u64 = 40;
pub const RATE: u32 = 44_100;
pub const MEMORY_FRAMES: u64 = MEMORY_SECONDS * RATE as u64;
/// Silence between hits so the drum-slot onset detector has a place to cut. 50 ms.
pub const GAP_FRAMES: u64 = RATE as u64 / 20;
pub const PADS: usize = 16;

#[derive(Debug)]
pub struct Clip {
    pub name: String,
    pub pcm: Vec<f32>,
}

impl Clip {
    pub fn frames(&self) -> u64 {
        (self.pcm.len() / 2) as u64
    }
}

pub struct Kit {
    pads: [Option<Clip>; PADS],
}

#[derive(Debug)]
pub enum PlaceError {
    NoPad,
    TooBig { clip_frames: u64, room_frames: u64 },
}

impl PlaceError {
    pub fn message(&self) -> String {
        match self {
            PlaceError::NoPad => "A drum slot has 16 slices.".into(),
            PlaceError::TooBig {
                clip_frames,
                room_frames,
            } => format!(
                "That hit is {:.1} s. Only {:.1} s is left.",
                *clip_frames as f64 / RATE as f64,
                *room_frames as f64 / RATE as f64
            ),
        }
    }
}

impl Kit {
    pub fn new() -> Self {
        Self {
            pads: std::array::from_fn(|_| None),
        }
    }

    pub fn get(&self, index: usize) -> Option<&Clip> {
        self.pads.get(index).and_then(|pad| pad.as_ref())
    }

    pub fn is_empty(&self) -> bool {
        self.pads.iter().all(|pad| pad.is_none())
    }

    pub fn hit_count(&self) -> usize {
        self.pads.iter().filter(|pad| pad.is_some()).count()
    }

    pub fn frames(&self) -> u64 {
        frames_of(&self.pads, None, 0)
    }

    #[cfg(test)]
    pub fn fraction(&self) -> f32 {
        (self.frames() as f32 / MEMORY_FRAMES as f32).clamp(0.0, 1.0)
    }

    #[cfg(test)]
    pub fn memory_label(&self) -> String {
        let frames = self.frames();
        let pct = ((frames as f64) * 100.0 / MEMORY_FRAMES as f64).round() as u32;
        format!("{:.1} s / 40 s · {pct}%", frames as f64 / RATE as f64)
    }

    /// Puts the clip on a pad, using the whole 40 seconds as this kit's limit.
    #[cfg(test)]
    pub fn try_place(&mut self, index: usize, clip: Clip) -> Result<(), PlaceError> {
        self.try_place_within(index, clip, MEMORY_FRAMES)
    }

    /// Puts the clip on a pad. `limit` is the most frames this kit may use. The kit is unchanged when the pad does not exist or the clip would pass the limit.
    pub fn try_place_within(
        &mut self,
        index: usize,
        clip: Clip,
        limit: u64,
    ) -> Result<(), PlaceError> {
        if index >= PADS {
            return Err(PlaceError::NoPad);
        }
        let clip_frames = clip.frames();
        if clip_frames == 0 {
            return Err(PlaceError::TooBig {
                clip_frames: 0,
                room_frames: self.room_within(index, limit),
            });
        }
        let next = frames_of(&self.pads, Some(index), clip_frames);
        if next > limit {
            return Err(PlaceError::TooBig {
                clip_frames,
                room_frames: self.room_within(index, limit),
            });
        }
        self.pads[index] = Some(clip);
        Ok(())
    }

    pub fn assemble(&self) -> Result<Vec<f32>, String> {
        if self.is_empty() {
            return Err("Add a hit first.".into());
        }
        let total = self.frames();
        if total > MEMORY_FRAMES {
            return Err("This kit is bigger than the PO-33's 40 seconds.".into());
        }
        let mut out = Vec::with_capacity(total as usize * 2);
        let mut started = false;
        for clip in self.pads.iter().flatten() {
            if started {
                out.extend(std::iter::repeat_n(0.0, GAP_FRAMES as usize * 2));
            }
            started = true;
            out.extend_from_slice(&clip.pcm);
        }
        Ok(out)
    }

    fn room_within(&self, index: usize, limit: u64) -> u64 {
        let without = frames_of(&self.pads, Some(index), 0);
        let others = self
            .pads
            .iter()
            .enumerate()
            .any(|(i, pad)| i != index && pad.is_some());
        let gap = if others { GAP_FRAMES } else { 0 };
        limit.saturating_sub(without.saturating_add(gap))
    }
}

pub const MELODIC_SLOTS: usize = 8;
pub const DRUM_SLOTS: usize = 8;

pub struct Pack {
    melodic: [Option<Clip>; MELODIC_SLOTS],
    drums: [Kit; DRUM_SLOTS],
}

impl Pack {
    pub fn new() -> Self {
        Self {
            melodic: std::array::from_fn(|_| None),
            drums: std::array::from_fn(|_| Kit::new()),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.melodic.iter().all(|slot| slot.is_none())
            && self.drums.iter().all(|kit| kit.is_empty())
    }

    pub fn melodic(&self, index: usize) -> Option<&Clip> {
        self.melodic.get(index).and_then(|slot| slot.as_ref())
    }

    pub fn drum(&self, index: usize) -> Option<&Kit> {
        self.drums.get(index)
    }

    pub fn clear_melodic(&mut self, index: usize) {
        if let Some(slot) = self.melodic.get_mut(index) {
            *slot = None;
        }
    }

    pub fn clear_drum(&mut self, index: usize) {
        if let Some(kit) = self.drums.get_mut(index) {
            *kit = Kit::new();
        }
    }

    pub fn take_melodic(&mut self, index: usize) -> Option<Clip> {
        self.melodic.get_mut(index)?.take()
    }

    pub fn take_hit(&mut self, drum: usize, hit: usize) -> Option<Clip> {
        self.drums.get_mut(drum)?.pads.get_mut(hit)?.take()
    }

    pub fn first_empty_hit(&self, drum: usize) -> Option<usize> {
        self.drums
            .get(drum)?
            .pads
            .iter()
            .position(|pad| pad.is_none())
    }

    pub fn hit_count_of(&self, drum: usize) -> usize {
        self.drums.get(drum).map(Kit::hit_count).unwrap_or(0)
    }

    pub fn swap_melodic(&mut self, a: usize, b: usize) {
        if a < MELODIC_SLOTS && b < MELODIC_SLOTS && a != b {
            self.melodic.swap(a, b);
        }
    }

    pub fn swap_drum(&mut self, a: usize, b: usize) {
        if a < DRUM_SLOTS && b < DRUM_SLOTS && a != b {
            self.drums.swap(a, b);
        }
    }

    pub fn clear_hit(&mut self, drum: usize, hit: usize) {
        if let Some(kit) = self.drums.get_mut(drum) {
            if let Some(pad) = kit.pads.get_mut(hit) {
                *pad = None;
            }
        }
    }

    pub fn frames(&self) -> u64 {
        let melodic: u64 = self.melodic.iter().flatten().map(Clip::frames).sum();
        let drums: u64 = self.drums.iter().map(Kit::frames).sum();
        melodic + drums
    }

    pub fn fraction(&self) -> f32 {
        (self.frames() as f32 / MEMORY_FRAMES as f32).clamp(0.0, 1.0)
    }

    pub fn memory_label(&self) -> String {
        let frames = self.frames();
        let pct = ((frames as f64) * 100.0 / MEMORY_FRAMES as f64).round() as u32;
        format!("{:.1} s / 40 s · {pct}%", frames as f64 / RATE as f64)
    }

    pub fn try_place_melodic(&mut self, index: usize, clip: Clip) -> Result<(), PlaceError> {
        if index >= MELODIC_SLOTS {
            return Err(PlaceError::NoPad);
        }
        let clip_frames = clip.frames();
        let without = self.frames() - self.melodic[index].as_ref().map(Clip::frames).unwrap_or(0);
        if clip_frames == 0 || without + clip_frames > MEMORY_FRAMES {
            return Err(PlaceError::TooBig {
                clip_frames,
                room_frames: MEMORY_FRAMES.saturating_sub(without),
            });
        }
        self.melodic[index] = Some(clip);
        Ok(())
    }

    /// Replaces every hit in a drum slot. The pack is unchanged when the new kit would pass 40 seconds.
    pub fn replace_drum(&mut self, drum: usize, hits: Vec<Clip>) -> Result<(), PlaceError> {
        if drum >= DRUM_SLOTS || hits.len() > PADS {
            return Err(PlaceError::NoPad);
        }
        let lengths: Vec<u64> = hits.iter().map(Clip::frames).collect();
        if lengths.iter().any(|frames| *frames == 0) {
            return Err(PlaceError::TooBig {
                clip_frames: 0,
                room_frames: 0,
            });
        }
        let audio: u64 = lengths.iter().copied().sum();
        let gaps = lengths.len().saturating_sub(1) as u64 * GAP_FRAMES;
        let kit_frames = audio + gaps;
        let current = self.drums[drum].frames();
        let others = self.frames().saturating_sub(current);
        if others + kit_frames > MEMORY_FRAMES {
            return Err(PlaceError::TooBig {
                clip_frames: kit_frames,
                room_frames: MEMORY_FRAMES.saturating_sub(others),
            });
        }
        self.drums[drum] = Kit::new();
        for (index, clip) in hits.into_iter().enumerate() {
            self.drums[drum].pads[index] = Some(clip);
        }
        Ok(())
    }

    pub fn try_place_hit(&mut self, drum: usize, hit: usize, clip: Clip) -> Result<(), PlaceError> {
        if drum >= DRUM_SLOTS {
            return Err(PlaceError::NoPad);
        }
        let others = self.frames().saturating_sub(self.drums[drum].frames());
        let limit = MEMORY_FRAMES.saturating_sub(others);
        self.drums[drum].try_place_within(hit, clip, limit)
    }

    /// Audio for one slot, 0–7 melodic and 8–15 drum. Empty slots have no audio.
    pub fn slot_pcm(&self, slot: usize) -> Result<Option<Vec<f32>>, String> {
        if self.frames() > MEMORY_FRAMES {
            return Err("This pack is bigger than the PO-33's 40 seconds.".into());
        }
        if slot < MELODIC_SLOTS {
            return Ok(self.melodic[slot].as_ref().map(|clip| clip.pcm.clone()));
        }
        let drum = slot - MELODIC_SLOTS;
        if drum >= DRUM_SLOTS {
            return Err("A PO-33 has 16 sound slots.".into());
        }
        if self.drums[drum].is_empty() {
            return Ok(None);
        }
        self.drums[drum].assemble().map(Some)
    }

    #[cfg(test)]
    fn force_melodic(&mut self, index: usize, clip: Clip) {
        self.melodic[index] = Some(clip);
    }
}

fn frames_of(pads: &[Option<Clip>; PADS], replace: Option<usize>, new_frames: u64) -> u64 {
    let mut lengths = Vec::new();
    for (index, pad) in pads.iter().enumerate() {
        if Some(index) == replace {
            if new_frames > 0 {
                lengths.push(new_frames);
            }
        } else if let Some(clip) = pad {
            lengths.push(clip.frames());
        }
    }
    let audio: u64 = lengths.iter().copied().sum();
    let gaps = lengths.len().saturating_sub(1) as u64 * GAP_FRAMES;
    audio + gaps
}

pub fn load_clip(path: &Path) -> Result<Clip, String> {
    let (pcm, rate, channels) = decode_channels(path)?;
    let stereo = match channels {
        1 => mono_to_stereo(&pcm),
        2 => pcm,
        _ => return Err("That file has more than two channels.".into()),
    };
    let pcm = resample_interleaved(&stereo, 2, rate, RATE)?;
    if pcm.is_empty() {
        return Err("That file has no audio.".into());
    }
    let name = path
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("clip")
        .to_string();
    Ok(Clip { name, pcm })
}

pub fn pack_dir_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    let trimmed = if trimmed.len() >= 4 && trimmed.to_ascii_lowercase().ends_with(".wav") {
        trimmed[..trimmed.len() - 4].trim()
    } else {
        trimmed
    };
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err("Name the pack first.".into());
    }
    if trimmed.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|', '\0'])
        || trimmed.ends_with('.')
        || trimmed.ends_with(' ')
    {
        return Err("That name cannot be a file name.".into());
    }
    Ok(trimmed.to_string())
}

pub fn write_pack(dir: &Path, pack: &Pack) -> Result<(), String> {
    if pack.is_empty() {
        return Err("Add a sound first.".into());
    }
    if pack.frames() > MEMORY_FRAMES {
        return Err("This pack is bigger than the PO-33's 40 seconds.".into());
    }
    let mut staged = Vec::new();
    for slot in 0..MELODIC_SLOTS + DRUM_SLOTS {
        if let Some(pcm) = pack.slot_pcm(slot)? {
            staged.push((format!("{:02}.wav", slot + 1), pcm));
        }
    }
    std::fs::create_dir_all(dir)
        .map_err(|err| format!("Could not create {}: {err}", dir.display()))?;
    let mut temps = Vec::new();
    for (name, pcm) in &staged {
        let temp = dir.join(format!(".staging-{name}"));
        if let Err(err) = write_kit_wav(&temp, pcm) {
            for path in &temps {
                let _ = std::fs::remove_file(path);
            }
            return Err(err);
        }
        temps.push(temp);
    }
    for n in 1..=MELODIC_SLOTS + DRUM_SLOTS {
        let path = dir.join(format!("{n:02}.wav"));
        if path.exists() {
            if let Err(err) = std::fs::remove_file(&path) {
                return Err(format!("Could not replace {}: {err}", path.display()));
            }
        }
    }
    for (temp, (name, _)) in temps.iter().zip(staged.iter()) {
        let dest = dir.join(name);
        if let Err(err) = std::fs::rename(temp, &dest) {
            return Err(format!("Could not write {}: {err}", dest.display()));
        }
    }
    Ok(())
}

#[cfg(test)]
pub fn kit_file_name(name: &str) -> Result<String, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() || trimmed == "." || trimmed == ".." {
        return Err("Name the kit first.".into());
    }
    if trimmed.contains(['\\', '/', ':', '*', '?', '"', '<', '>', '|', '\0'])
        || trimmed.ends_with('.')
        || trimmed.ends_with(' ')
    {
        return Err("That name cannot be a file name.".into());
    }
    if trimmed.to_ascii_lowercase().ends_with(".wav") {
        Ok(trimmed.to_string())
    } else {
        Ok(format!("{trimmed}.wav"))
    }
}

pub fn write_kit_wav(path: &Path, pcm: &[f32]) -> Result<(), String> {
    let frames = pcm.len() / 2;
    if frames == 0 {
        return Err("Add a hit first.".into());
    }
    if frames as u64 > MEMORY_FRAMES || pcm.len() % 2 != 0 {
        return Err("This kit is bigger than the PO-33's 40 seconds.".into());
    }
    let data_bytes = pcm.len() * 2;
    let mut bytes = Vec::with_capacity(44 + data_bytes);
    bytes.extend_from_slice(b"RIFF");
    bytes.extend_from_slice(&(36 + data_bytes as u32).to_le_bytes());
    bytes.extend_from_slice(b"WAVEfmt ");
    bytes.extend_from_slice(&16u32.to_le_bytes());
    bytes.extend_from_slice(&1u16.to_le_bytes());
    bytes.extend_from_slice(&2u16.to_le_bytes());
    bytes.extend_from_slice(&RATE.to_le_bytes());
    bytes.extend_from_slice(&(RATE * 4).to_le_bytes());
    bytes.extend_from_slice(&4u16.to_le_bytes());
    bytes.extend_from_slice(&16u16.to_le_bytes());
    bytes.extend_from_slice(b"data");
    bytes.extend_from_slice(&(data_bytes as u32).to_le_bytes());
    for sample in pcm {
        let clamped = sample.clamp(-1.0, 1.0);
        let wide = (clamped * 32767.0).round() as i16;
        bytes.extend_from_slice(&wide.to_le_bytes());
    }
    let tmp = path.with_extension("wav.part");
    std::fs::write(&tmp, &bytes)
        .map_err(|err| format!("Could not write {}: {err}", tmp.display()))?;
    if let Err(err) = std::fs::rename(&tmp, path) {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!("Could not write {}: {err}", path.display()));
    }
    Ok(())
}

fn mono_to_stereo(mono: &[f32]) -> Vec<f32> {
    let mut stereo = Vec::with_capacity(mono.len() * 2);
    for sample in mono {
        stereo.push(*sample);
        stereo.push(*sample);
    }
    stereo
}

#[cfg(test)]
mod tests {
    use super::*;

    fn silence(frames: u64) -> Clip {
        Clip {
            name: "hit".into(),
            pcm: vec![0.0; frames as usize * 2],
        }
    }

    fn marked(name: &str, sample: f32, frames: u64) -> Clip {
        let mut pcm = vec![0.0; frames as usize * 2];
        pcm[0] = sample;
        pcm[1] = sample;
        Clip {
            name: name.into(),
            pcm,
        }
    }

    #[test]
    fn empty_kit_uses_no_memory() {
        let kit = Kit::new();
        assert_eq!(kit.frames(), 0);
        assert_eq!(kit.fraction(), 0.0);
        assert_eq!(kit.memory_label(), "0.0 s / 40 s · 0%");
    }

    #[test]
    fn gaps_count_and_empty_pads_do_not() {
        let mut kit = Kit::new();
        kit.try_place(0, marked("kick", 0.5, 100)).unwrap();
        kit.try_place(2, marked("snare", -0.25, 40)).unwrap();
        assert_eq!(kit.frames(), 100 + GAP_FRAMES + 40);
        let pcm = kit.assemble().unwrap();
        assert_eq!(pcm.len() / 2, kit.frames() as usize);
        assert!((pcm[0] - 0.5).abs() < 0.0001);
        let gap = &pcm[200..200 + GAP_FRAMES as usize * 2];
        assert!(gap.iter().all(|sample| *sample == 0.0));
        let snare = 200 + GAP_FRAMES as usize * 2;
        assert!((pcm[snare] - -0.25).abs() < 0.0001);
    }

    #[test]
    fn bar_shows_seconds_and_percent() {
        let mut kit = Kit::new();
        kit.try_place(3, silence(546_840)).unwrap();
        assert_eq!(kit.memory_label(), "12.4 s / 40 s · 31%");
    }

    #[test]
    fn a_full_kit_is_allowed() {
        let mut kit = Kit::new();
        kit.try_place(0, silence(MEMORY_FRAMES)).unwrap();
        assert_eq!(kit.memory_label(), "40.0 s / 40 s · 100%");
        assert!((kit.fraction() - 1.0).abs() < 0.0001);
    }

    #[test]
    fn tells_how_much_time_is_left() {
        let mut kit = Kit::new();
        let room = 92_610;
        kit.try_place(0, silence(MEMORY_FRAMES - room - GAP_FRAMES))
            .unwrap();
        let err = kit.try_place(1, silence(405_720)).unwrap_err();
        assert_eq!(err.message(), "That hit is 9.2 s. Only 2.1 s is left.");
        assert!(kit.get(1).is_none());
    }

    #[test]
    fn refuses_a_clip_that_would_pass_forty_seconds() {
        let mut kit = Kit::new();
        kit.try_place(0, silence(MEMORY_FRAMES - 1_000)).unwrap();
        let before = kit.frames();
        let err = kit
            .try_place(1, silence(1_000 + GAP_FRAMES + 1))
            .unwrap_err();
        assert_eq!(kit.frames(), before);
        assert!(kit.get(1).is_none());
        let message = err.message();
        assert!(message.contains("is left"), "{message}");
        let huge = kit.try_place(4, silence(MEMORY_FRAMES + RATE as u64));
        assert!(huge.is_err());
        assert_eq!(kit.frames(), before);
    }

    #[test]
    fn replacing_a_pad_uses_the_new_length() {
        let mut kit = Kit::new();
        kit.try_place(0, silence(RATE as u64)).unwrap();
        kit.try_place(0, silence(RATE as u64 * 2)).unwrap();
        assert_eq!(kit.frames(), RATE as u64 * 2);
        let err = kit.try_place(0, silence(MEMORY_FRAMES + 1)).unwrap_err();
        assert!(err.message().contains("40"));
        assert_eq!(kit.get(0).unwrap().frames(), RATE as u64 * 2);
    }

    #[test]
    fn refuses_a_seventeenth_pad() {
        let mut kit = Kit::new();
        let err = kit.try_place(16, silence(10)).unwrap_err();
        assert!(matches!(err, PlaceError::NoPad));
        assert!(kit.is_empty());
    }

    #[test]
    fn save_does_not_write_an_oversize_kit() {
        let dir = std::env::temp_dir().join(format!("po33-kit-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("too-big.wav");
        let pcm = vec![0.0; (MEMORY_FRAMES as usize + 1) * 2];
        let err = write_kit_wav(&path, &pcm).unwrap_err();
        assert!(err.contains("40"), "{err}");
        assert!(!path.exists());
        assert!(!dir.join("too-big.wav.part").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn mono_clip_becomes_stereo() {
        let dir = std::env::temp_dir().join(format!("po33-kit-mono-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("hat.wav");
        write_wav(&path, 44_100, 1, &[0, 16_000, -16_000]);
        let clip = load_clip(&path).unwrap();
        assert_eq!(clip.name, "hat");
        assert_eq!(clip.pcm.len(), 6);
        assert!((clip.pcm[2] - clip.pcm[3]).abs() < 0.0001);
        assert!(clip.pcm[2] > 0.4);
        assert!(clip.pcm[4] < -0.4);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn refuses_more_than_two_channels() {
        let dir = std::env::temp_dir().join(format!("po33-kit-tri-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("wide.wav");
        write_wav(&path, 44_100, 3, &[0, 1000, -1000]);
        let err = load_clip(&path).unwrap_err();
        assert!(err.contains("two channels"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn resamples_to_the_kit_rate() {
        let dir = std::env::temp_dir().join(format!("po33-kit-rate-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("slow.wav");
        let mut samples = vec![0i32; 4_096 * 2];
        samples[4_000] = 20_000;
        samples[4_001] = -20_000;
        write_wav(&path, 8_000, 2, &samples);
        let clip = load_clip(&path).unwrap();
        let expect = 4_096.0 * 44_100.0 / 8_000.0;
        let got = clip.frames() as f64;
        assert!(
            (got - expect).abs() / expect < 0.02,
            "got {got} expect {expect}"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn melodic_and_drum_share_one_budget() {
        let mut pack = Pack::new();
        assert_eq!(pack.frames(), 0);
        assert_eq!(pack.memory_label(), "0.0 s / 40 s · 0%");
        pack.try_place_melodic(0, silence(1_000)).unwrap();
        pack.try_place_hit(0, 0, marked("kick", 0.5, 100)).unwrap();
        pack.try_place_hit(0, 2, marked("snare", -0.25, 40))
            .unwrap();
        assert_eq!(pack.frames(), 1_000 + 100 + GAP_FRAMES + 40);
        let drum = pack.slot_pcm(8).unwrap().unwrap();
        assert_eq!(drum.len() / 2, (100 + GAP_FRAMES + 40) as usize);
        assert!(pack.slot_pcm(1).unwrap().is_none());
        assert!((drum[0] - 0.5).abs() < 0.0001);
    }

    #[test]
    fn a_clip_that_would_pass_forty_seconds_changes_nothing() {
        let mut pack = Pack::new();
        pack.try_place_melodic(2, silence(MEMORY_FRAMES - 1_000))
            .unwrap();
        let before = pack.frames();
        let err = pack.try_place_hit(1, 0, silence(1_001)).unwrap_err();
        assert!(err.message().contains("is left"), "{}", err.message());
        assert_eq!(pack.frames(), before);
        assert!(pack.drum(1).unwrap().is_empty());
        assert!(pack.melodic(2).is_some());
    }

    #[test]
    fn refuses_a_seventeenth_hit_in_one_drum_slot() {
        let mut pack = Pack::new();
        let err = pack.try_place_hit(0, 16, silence(10)).unwrap_err();
        assert!(matches!(err, PlaceError::NoPad));
        assert!(pack.is_empty());
    }

    #[test]
    fn save_writes_only_filled_slots() {
        let dir = std::env::temp_dir().join(format!("po33-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut pack = Pack::new();
        pack.try_place_melodic(0, silence(100)).unwrap();
        pack.try_place_melodic(2, silence(50)).unwrap();
        pack.try_place_hit(0, 0, silence(80)).unwrap();
        pack.try_place_hit(0, 3, silence(20)).unwrap();
        write_pack(&dir, &pack).unwrap();
        assert!(dir.join("01.wav").is_file());
        assert!(!dir.join("02.wav").exists());
        assert!(dir.join("03.wav").is_file());
        assert!(dir.join("09.wav").is_file());
        assert!(!dir.join("10.wav").exists());
        let (pcm, rate) = crate::play::decode_stereo(&dir.join("01.wav")).unwrap();
        assert_eq!(rate, 44_100);
        assert_eq!(pcm.len() / 2, 100);
        let (drum, _) = crate::play::decode_stereo(&dir.join("09.wav")).unwrap();
        assert_eq!(drum.len() / 2, (80 + GAP_FRAMES + 20) as usize);

        pack.clear_melodic(2);
        write_pack(&dir, &pack).unwrap();
        assert!(!dir.join("03.wav").exists());
        assert!(dir.join("01.wav").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn save_does_not_write_an_oversize_pack() {
        let dir = std::env::temp_dir().join(format!("po33-pack-big-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut pack = Pack::new();
        pack.force_melodic(0, silence(MEMORY_FRAMES));
        pack.force_melodic(1, silence(1));
        let err = write_pack(&dir, &pack).unwrap_err();
        assert!(err.contains("40"), "{err}");
        assert!(!dir.exists());
    }

    #[test]
    fn kit_names() {
        assert_eq!(kit_file_name("my-kit").unwrap(), "my-kit.wav");
        assert_eq!(kit_file_name("  My Kit.WAV ").unwrap(), "My Kit.WAV");
        assert!(kit_file_name("a/b").is_err());
        assert!(kit_file_name("..").is_err());
        assert!(kit_file_name("   ").is_err());
        assert_eq!(pack_dir_name("my-pack").unwrap(), "my-pack");
        assert_eq!(pack_dir_name("  My Pack.WAV ").unwrap(), "My Pack");
        assert!(pack_dir_name("a/b").is_err());
        assert!(pack_dir_name("..").is_err());
    }

    #[test]
    fn a_hit_keeps_its_sound_and_a_fresh_pack_is_empty() {
        let mut pack = Pack::new();
        pack.try_place_melodic(2, marked("piano", 0.2, 80)).unwrap();
        pack.try_place_hit(1, 15, marked("hat", 0.8, 20)).unwrap();
        let hit = pack.drum(1).unwrap().get(15).unwrap();
        assert!((hit.pcm[0] - 0.8).abs() < 0.0001);
        assert_eq!(hit.pcm.len() / 2, 20);
        assert!(pack.melodic(2).is_some());
        let cleared = Pack::new();
        assert!(cleared.is_empty());
        assert!(cleared.drum(1).unwrap().get(15).is_none());
        assert!(cleared.melodic(2).is_none());
    }

    fn write_wav(path: &Path, rate: u32, channels: u16, samples: &[i32]) {
        let data_bytes = samples.len() * 2;
        let block = channels as u32 * 2;
        let mut bytes = Vec::with_capacity(44 + data_bytes);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + data_bytes as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&rate.to_le_bytes());
        bytes.extend_from_slice(&(rate * block).to_le_bytes());
        bytes.extend_from_slice(&(block as u16).to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data_bytes as u32).to_le_bytes());
        for sample in samples {
            bytes.extend_from_slice(&(*sample as i16).to_le_bytes());
        }
        std::fs::write(path, bytes).unwrap();
    }
}
