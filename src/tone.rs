use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::kit::{self, Clip, Pack, RATE};

/// Lowest drawn pitch: C2.
pub const LOW: u8 = 36;
/// Highest drawn pitch: C5.
pub const HIGH: u8 = 72;
pub const STEPS: u8 = 32;
const MAX_VOICES: usize = 8;
const MAX_NOTES: usize = 64;
const PREVIEW_SECONDS: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Note {
    pub pitch: u8,
    pub start: u8,
    pub length: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Roll {
    notes: Vec<Note>,
}

#[derive(Debug, PartialEq, Eq)]
pub enum RollError {
    TooManyAtOnce,
    TooManyNotes,
    OutOfRange,
    Empty,
}

impl RollError {
    pub fn message(&self) -> String {
        match self {
            RollError::TooManyAtOnce => "Eight notes can sound at once.".into(),
            RollError::TooManyNotes => "The roll holds 64 notes.".into(),
            RollError::OutOfRange => "That note is outside the roll.".into(),
            RollError::Empty => "Draw a note first.".into(),
        }
    }
}

impl Roll {
    pub fn new() -> Self {
        Self { notes: Vec::new() }
    }

    pub fn is_empty(&self) -> bool {
        self.notes.is_empty()
    }

    pub fn notes(&self) -> &[Note] {
        &self.notes
    }

    pub fn clear(&mut self) {
        self.notes.clear();
    }

    pub fn covers(&self, pitch: u8, step: u8) -> bool {
        self.index_covering(pitch, step).is_some()
    }

    pub fn index_covering(&self, pitch: u8, step: u8) -> Option<usize> {
        self.notes
            .iter()
            .position(|note| note_covers(note, pitch, step))
    }

    pub fn try_start(&mut self, pitch: u8, step: u8) -> Result<usize, RollError> {
        if !on_grid(pitch, step) {
            return Err(RollError::OutOfRange);
        }
        if let Some(index) = self
            .notes
            .iter()
            .position(|note| note_covers(note, pitch, step))
        {
            return Ok(index);
        }
        if self.notes.len() >= MAX_NOTES {
            return Err(RollError::TooManyNotes);
        }
        self.notes.push(Note {
            pitch,
            start: step,
            length: 1,
        });
        if simultaneous(&self.notes) > MAX_VOICES {
            self.notes.pop();
            return Err(RollError::TooManyAtOnce);
        }
        Ok(self.notes.len() - 1)
    }

    pub fn try_start_pad(&mut self, pad: u8, step: u8) -> Result<usize, RollError> {
        if pad >= 8 || step >= STEPS {
            return Err(RollError::OutOfRange);
        }
        if let Some(index) = self.index_covering(pad, step) {
            return Ok(index);
        }
        if self.notes.len() >= MAX_NOTES {
            return Err(RollError::TooManyNotes);
        }
        self.notes.push(Note {
            pitch: pad,
            start: step,
            length: 1,
        });
        if simultaneous(&self.notes) > MAX_VOICES {
            self.notes.pop();
            return Err(RollError::TooManyAtOnce);
        }
        Ok(self.notes.len() - 1)
    }

    pub fn try_extend(&mut self, index: usize, step: u8) -> Result<(), RollError> {
        let Some(note) = self.notes.get(index).copied() else {
            return Err(RollError::OutOfRange);
        };
        if step < note.start || step >= STEPS {
            return Ok(());
        }
        let mut length = step - note.start + 1;
        for other in &self.notes {
            if other.pitch == note.pitch && other.start > note.start {
                length = length.min(other.start - note.start);
            }
        }
        if length == note.length {
            return Ok(());
        }
        self.notes[index].length = length;
        if simultaneous(&self.notes) > MAX_VOICES {
            self.notes[index].length = note.length;
            return Err(RollError::TooManyAtOnce);
        }
        Ok(())
    }

    pub fn remove_covering(&mut self, pitch: u8, step: u8) -> bool {
        if let Some(index) = self
            .notes
            .iter()
            .position(|note| note_covers(note, pitch, step))
        {
            self.notes.remove(index);
            true
        } else {
            false
        }
    }

    /// The first sixteenth with no note sounding. A chord lands there.
    pub fn first_empty_step(&self) -> Option<u8> {
        (0..STEPS).find(|step| {
            !self.notes.iter().any(|note| {
                note.start <= *step && *step < note.start.saturating_add(note.length)
            })
        })
    }

    /// Writes every pitch at one step, or leaves the roll unchanged.
    pub fn place_chord(&mut self, pitches: &[u8], step: u8, length: u8) -> Result<(), RollError> {
        if pitches.is_empty() {
            return Err(RollError::Empty);
        }
        if pitches.len() > MAX_VOICES {
            return Err(RollError::TooManyAtOnce);
        }
        if step >= STEPS {
            return Err(RollError::OutOfRange);
        }
        let length = length.max(1).min(STEPS - step);
        let mut next = self.notes.clone();
        for &pitch in pitches {
            if !on_grid(pitch, step) {
                return Err(RollError::OutOfRange);
            }
            next.push(Note {
                pitch,
                start: step,
                length,
            });
        }
        if next.len() > MAX_NOTES {
            return Err(RollError::TooManyNotes);
        }
        if same_pitch_overlap(&next) || simultaneous(&next) > MAX_VOICES {
            return Err(RollError::TooManyAtOnce);
        }
        self.notes = next;
        Ok(())
    }

    pub fn stamp_minor7(&mut self, root: u8) -> Result<(), RollError> {
        self.stamp(root, &[0, 3, 7, 10])
    }

    /// Root, minor third, minor seventh, and ninth. The fifth is left out so the stamp is four notes.
    pub fn stamp_minor9(&mut self, root: u8) -> Result<(), RollError> {
        self.stamp(root, &[0, 3, 10, 14])
    }

    fn stamp(&mut self, root: u8, intervals: &[u8]) -> Result<(), RollError> {
        let mut pitches = Vec::with_capacity(intervals.len());
        for interval in intervals {
            let pitch = root as u16 + u16::from(*interval);
            if !(u16::from(LOW)..=u16::from(HIGH)).contains(&pitch) {
                return Err(RollError::OutOfRange);
            }
            pitches.push(pitch as u8);
        }
        let mut next = self.notes.clone();
        next.retain(|note| {
            let overlaps = note.start < 8 && note.start + note.length > 0;
            !(overlaps && pitches.contains(&note.pitch))
        });
        for pitch in pitches {
            next.push(Note {
                pitch,
                start: 0,
                length: 8,
            });
        }
        if next.len() > MAX_NOTES {
            return Err(RollError::TooManyNotes);
        }
        if simultaneous(&next) > MAX_VOICES {
            return Err(RollError::TooManyAtOnce);
        }
        self.notes = next;
        Ok(())
    }

    /// Moves every listed note by the same step and pitch delta. Nothing changes if one note would leave the grid, overlap itself, or break the voice cap.
    pub fn try_shift(
        &mut self,
        indices: &[usize],
        delta_step: i32,
        delta_pitch: i32,
        low: u8,
        high: u8,
    ) -> Result<(), RollError> {
        if indices.is_empty() || (delta_step == 0 && delta_pitch == 0) {
            return Ok(());
        }
        let mut next = self.notes.clone();
        for &index in indices {
            let Some(note) = next.get(index).copied() else {
                return Err(RollError::OutOfRange);
            };
            let start = i32::from(note.start) + delta_step;
            let pitch = i32::from(note.pitch) + delta_pitch;
            if start < 0 || pitch < i32::from(low) || pitch > i32::from(high) {
                return Err(RollError::OutOfRange);
            }
            let start = start as u8;
            if u16::from(start) + u16::from(note.length) > u16::from(STEPS) {
                return Err(RollError::OutOfRange);
            }
            next[index].start = start;
            next[index].pitch = pitch as u8;
        }
        if same_pitch_overlap(&next) {
            return Err(RollError::OutOfRange);
        }
        if simultaneous(&next) > MAX_VOICES {
            return Err(RollError::TooManyAtOnce);
        }
        self.notes = next;
        Ok(())
    }

    pub fn try_set_length(&mut self, index: usize, length: u8) -> Result<(), RollError> {
        let Some(note) = self.notes.get(index).copied() else {
            return Err(RollError::OutOfRange);
        };
        if length == 0 || note.start >= STEPS {
            return Err(RollError::OutOfRange);
        }
        let mut length = length;
        if u16::from(note.start) + u16::from(length) > u16::from(STEPS) {
            length = STEPS - note.start;
        }
        for other in &self.notes {
            if other.pitch == note.pitch && other.start > note.start {
                length = length.min(other.start - note.start);
            }
        }
        if length == 0 || length == note.length {
            return Ok(());
        }
        self.notes[index].length = length;
        if simultaneous(&self.notes) > MAX_VOICES {
            self.notes[index].length = note.length;
            return Err(RollError::TooManyAtOnce);
        }
        Ok(())
    }

    pub fn remove_indices(&mut self, indices: &[usize]) {
        let mut indices: Vec<usize> = indices
            .iter()
            .copied()
            .filter(|index| *index < self.notes.len())
            .collect();
        indices.sort_unstable();
        indices.dedup();
        for index in indices.into_iter().rev() {
            self.notes.remove(index);
        }
    }

    /// Copies the selection one bar later. With an empty selection, copies the first bar into the second.
    pub fn duplicate(&mut self, indices: &[usize]) -> Result<(), RollError> {
        let sources: Vec<Note> = if indices.is_empty() {
            self.notes
                .iter()
                .copied()
                .filter(|note| note.start < 16)
                .collect()
        } else {
            let mut picked = Vec::new();
            for &index in indices {
                let Some(note) = self.notes.get(index).copied() else {
                    return Err(RollError::OutOfRange);
                };
                picked.push(note);
            }
            picked
        };
        if sources.is_empty() {
            return Ok(());
        }
        let mut next = self.notes.clone();
        for note in sources {
            let start = u16::from(note.start) + 16;
            if start >= u16::from(STEPS) {
                continue;
            }
            let mut length = u16::from(note.length);
            if start + length > u16::from(STEPS) {
                length = u16::from(STEPS) - start;
            }
            if length == 0 {
                continue;
            }
            next.push(Note {
                pitch: note.pitch,
                start: start as u8,
                length: length as u8,
            });
        }
        if next.len() == self.notes.len() {
            return Ok(());
        }
        if next.len() > MAX_NOTES {
            return Err(RollError::TooManyNotes);
        }
        if same_pitch_overlap(&next) || simultaneous(&next) > MAX_VOICES {
            return Err(RollError::TooManyAtOnce);
        }
        self.notes = next;
        Ok(())
    }
}

fn same_pitch_overlap(notes: &[Note]) -> bool {
    for (index, note) in notes.iter().enumerate() {
        let end = note.start + note.length;
        for other in &notes[index + 1..] {
            if other.pitch != note.pitch {
                continue;
            }
            let other_end = other.start + other.length;
            if note.start < other_end && other.start < end {
                return true;
            }
        }
    }
    false
}

fn on_grid(pitch: u8, step: u8) -> bool {
    (LOW..=HIGH).contains(&pitch) && step < STEPS
}

fn note_covers(note: &Note, pitch: u8, step: u8) -> bool {
    note.pitch == pitch && step >= note.start && step < note.start + note.length
}

fn simultaneous(notes: &[Note]) -> usize {
    (0..STEPS)
        .map(|step| {
            notes
                .iter()
                .filter(|note| step >= note.start && step < note.start + note.length)
                .count()
        })
        .max()
        .unwrap_or(0)
}

pub const DRUM_NAMES: [&str; 8] = [
    "Kick", "Snare", "Hat", "Open", "Clap", "Rim", "Shaker", "Perc",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Preset {
    Suitcase,
    Stab,
    Soft,
    Pad,
    Acid,
    Sub,
    Upright,
    Mute,
    Bell,
    #[serde(rename = "808")]
    Eight,
    Drums,
}

impl Preset {
    pub const ALL: [Preset; 11] = [
        Preset::Suitcase,
        Preset::Stab,
        Preset::Soft,
        Preset::Pad,
        Preset::Acid,
        Preset::Sub,
        Preset::Upright,
        Preset::Mute,
        Preset::Bell,
        Preset::Eight,
        Preset::Drums,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Suitcase => "Suitcase",
            Preset::Stab => "Stab",
            Preset::Soft => "Soft",
            Preset::Pad => "Pad",
            Preset::Acid => "Acid",
            Preset::Sub => "Sub",
            Preset::Upright => "Upright",
            Preset::Mute => "Mute",
            Preset::Bell => "Bell",
            Preset::Eight => "808",
            Preset::Drums => "Drums",
        }
    }

    pub fn is_rhodes(self) -> bool {
        matches!(
            self,
            Preset::Suitcase | Preset::Stab | Preset::Soft | Preset::Upright
        )
    }

    pub fn is_synth(self) -> bool {
        matches!(self, Preset::Pad | Preset::Acid | Preset::Sub)
    }

    pub fn is_pluck(self) -> bool {
        matches!(self, Preset::Mute | Preset::Bell)
    }

    pub fn is_eight(self) -> bool {
        matches!(self, Preset::Eight)
    }

    pub fn is_drums(self) -> bool {
        matches!(self, Preset::Drums)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Wave {
    Sine,
    Triangle,
    Saw,
    Square,
}

impl Wave {
    pub const ALL: [Wave; 4] = [Wave::Sine, Wave::Triangle, Wave::Saw, Wave::Square];

    pub fn label(self) -> &'static str {
        match self {
            Wave::Sine => "Sine",
            Wave::Triangle => "Triangle",
            Wave::Saw => "Saw",
            Wave::Square => "Square",
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct RhodesKnobs {
    pub tone: f32,
    pub click: f32,
    pub tremolo: f32,
    pub tremolo_rate: f32,
    pub chorus: f32,
    pub tape: f32,
    pub decay: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct SynthKnobs {
    pub wave_a: Wave,
    pub wave_b: Wave,
    pub octave_b: i32,
    pub detune: f32,
    pub b_mix: f32,
    pub noise: f32,
    pub cutoff: f32,
    pub resonance: f32,
    pub filter_env: f32,
    pub attack: f32,
    pub decay: f32,
    pub sustain: f32,
    pub chorus: f32,
    pub tape: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct PluckKnobs {
    pub tone: f32,
    pub decay: f32,
    pub mute: f32,
    pub chorus: f32,
    pub tape: f32,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub struct EightKnobs {
    pub decay: f32,
    pub punch: f32,
    pub click: f32,
    pub drive: f32,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Tone {
    pub preset: Preset,
    pub rhodes: RhodesKnobs,
    pub synth: SynthKnobs,
    pub pluck: PluckKnobs,
    pub eight: EightKnobs,
}

impl Tone {
    pub fn new() -> Self {
        let mut tone = Self {
            preset: Preset::Suitcase,
            rhodes: rhodes_suitcase(),
            synth: synth_pad(),
            pluck: pluck_mute(),
            eight: eight_bass(),
        };
        tone.apply_preset();
        tone
    }

    pub fn apply_preset(&mut self) {
        match self.preset {
            Preset::Suitcase => self.rhodes = rhodes_suitcase(),
            Preset::Stab => self.rhodes = rhodes_stab(),
            Preset::Soft => self.rhodes = rhodes_soft(),
            Preset::Upright => self.rhodes = rhodes_upright(),
            Preset::Pad => self.synth = synth_pad(),
            Preset::Acid => self.synth = synth_acid(),
            Preset::Sub => self.synth = synth_sub(),
            Preset::Mute => self.pluck = pluck_mute(),
            Preset::Bell => self.pluck = pluck_bell(),
            Preset::Eight => self.eight = eight_bass(),
            Preset::Drums => {}
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ClipDraft {
    pub tone: Tone,
    pub roll: Roll,
}

impl Default for ClipDraft {
    fn default() -> Self {
        Self {
            tone: Tone::new(),
            roll: Roll::new(),
        }
    }
}

fn rhodes_suitcase() -> RhodesKnobs {
    RhodesKnobs {
        tone: 0.35,
        click: 0.25,
        tremolo: 0.45,
        tremolo_rate: 5.5,
        chorus: 0.4,
        tape: 0.35,
        decay: 2.2,
    }
}

fn rhodes_stab() -> RhodesKnobs {
    RhodesKnobs {
        tone: 0.55,
        click: 0.7,
        tremolo: 0.1,
        tremolo_rate: 4.0,
        chorus: 0.2,
        tape: 0.25,
        decay: 0.45,
    }
}

fn rhodes_soft() -> RhodesKnobs {
    RhodesKnobs {
        tone: 0.28,
        click: 0.12,
        tremolo: 0.15,
        tremolo_rate: 3.5,
        chorus: 0.3,
        tape: 0.55,
        decay: 3.0,
    }
}

fn synth_pad() -> SynthKnobs {
    SynthKnobs {
        wave_a: Wave::Saw,
        wave_b: Wave::Saw,
        octave_b: 1,
        detune: 6.0,
        b_mix: 0.7,
        noise: 0.04,
        cutoff: 700.0,
        resonance: 0.12,
        filter_env: 0.25,
        attack: 0.45,
        decay: 0.9,
        sustain: 0.72,
        chorus: 0.35,
        tape: 0.25,
    }
}

fn synth_acid() -> SynthKnobs {
    SynthKnobs {
        wave_a: Wave::Saw,
        wave_b: Wave::Saw,
        octave_b: 0,
        detune: 0.0,
        b_mix: 0.0,
        noise: 0.0,
        cutoff: 320.0,
        resonance: 0.72,
        filter_env: 3.2,
        attack: 0.004,
        decay: 0.16,
        sustain: 0.04,
        chorus: 0.08,
        tape: 0.3,
    }
}

fn synth_sub() -> SynthKnobs {
    SynthKnobs {
        wave_a: Wave::Sine,
        wave_b: Wave::Sine,
        octave_b: -1,
        detune: 0.0,
        b_mix: 0.0,
        noise: 0.0,
        cutoff: 180.0,
        resonance: 0.0,
        filter_env: 0.0,
        attack: 0.008,
        decay: 0.4,
        sustain: 0.15,
        chorus: 0.0,
        tape: 0.12,
    }
}

fn rhodes_upright() -> RhodesKnobs {
    RhodesKnobs {
        tone: 0.62,
        click: 0.85,
        tremolo: 0.0,
        tremolo_rate: 4.0,
        chorus: 0.08,
        tape: 0.4,
        decay: 1.1,
    }
}

fn pluck_mute() -> PluckKnobs {
    PluckKnobs {
        tone: 0.22,
        decay: 0.28,
        mute: 0.82,
        chorus: 0.12,
        tape: 0.4,
    }
}

fn pluck_bell() -> PluckKnobs {
    PluckKnobs {
        tone: 0.78,
        decay: 1.6,
        mute: 0.12,
        chorus: 0.28,
        tape: 0.18,
    }
}

fn eight_bass() -> EightKnobs {
    EightKnobs {
        decay: 0.55,
        punch: 0.72,
        click: 0.6,
        drive: 0.48,
    }
}

pub fn step_frames(tempo: f32) -> u64 {
    let tempo = f64::from(tempo).clamp(70.0, 140.0);
    (f64::from(RATE) * 60.0 / tempo / 4.0).round() as u64
}

fn tail_frames() -> u64 {
    (f64::from(RATE) * 0.2).round() as u64
}

fn clip_frames(roll: &Roll, tempo: f32, swing: f32) -> u64 {
    let step = step_frames(tempo);
    let last = roll
        .notes
        .iter()
        .map(|note| {
            let onset = u64::from(note.start) * step + swing_offset(swing, step, note.start);
            onset + u64::from(note.length) * step
        })
        .max()
        .unwrap_or(0);
    (last + tail_frames()).min(8 * u64::from(RATE))
}

pub fn bar_frames(tempo: f32) -> u64 {
    u64::from(STEPS) * step_frames(tempo)
}

/// Delay for an odd sixteenth. 50% is straight. 66% is about a third of a step.
pub fn swing_offset(swing: f32, step_frames: u64, step_index: u8) -> u64 {
    if step_index % 2 == 0 {
        return 0;
    }
    let swing = swing.clamp(0.5, 0.66);
    let amount = (swing - 0.5) / 0.16 * 0.33;
    (amount * step_frames as f32).round() as u64
}

fn on_piano(pitch: u8) -> bool {
    (LOW..=HIGH).contains(&pitch)
}

fn playable(tone: &Tone, roll: &Roll) -> bool {
    if tone.preset.is_drums() {
        roll.notes().iter().any(|note| note.pitch < 8)
    } else {
        roll.notes().iter().any(|note| on_piano(note.pitch))
    }
}

pub fn render(tone: &Tone, roll: &Roll, tempo: f32) -> Result<Vec<f32>, RollError> {
    render_swung(tone, roll, tempo, 0.5)
}

pub fn render_swung(
    tone: &Tone,
    roll: &Roll,
    tempo: f32,
    swing: f32,
) -> Result<Vec<f32>, RollError> {
    if !playable(tone, roll) {
        return Err(RollError::Empty);
    }
    let frames = clip_frames(roll, tempo, swing) as usize;
    Ok(render_voice(tone, roll, tempo, swing, frames, true))
}

pub fn render_bars(
    tone: &Tone,
    roll: &Roll,
    tempo: f32,
    swing: f32,
) -> Result<Vec<f32>, RollError> {
    if !playable(tone, roll) {
        return Err(RollError::Empty);
    }
    let frames = bar_frames(tempo) as usize;
    Ok(render_voice(tone, roll, tempo, swing, frames, false))
}

pub fn mix_bars(clips: &[ClipDraft], tempo: f32, swing: f32) -> Result<Vec<f32>, RollError> {
    let frames = bar_frames(tempo) as usize;
    let mut mix = vec![0.0f32; frames * 2];
    let mut any = false;
    for clip in clips {
        if !playable(&clip.tone, &clip.roll) {
            continue;
        }
        any = true;
        let pcm = render_voice(&clip.tone, &clip.roll, tempo, swing, frames, false);
        for (dst, src) in mix.iter_mut().zip(&pcm) {
            *dst += *src;
        }
    }
    if !any {
        return Err(RollError::Empty);
    }
    peak_limit(&mut mix, 0.9);
    Ok(mix)
}

fn render_voice(
    tone: &Tone,
    roll: &Roll,
    tempo: f32,
    swing: f32,
    frames: usize,
    fade: bool,
) -> Vec<f32> {
    let mut mono = vec![0.0; frames];
    let step = step_frames(tempo);
    for note in roll.notes() {
        let delay = swing_offset(swing, step, note.start);
        voice_into(&mut mono, tone, note, step, delay);
    }
    finish_for(tone, &mono, fade)
}

fn voice_into(mono: &mut [f32], tone: &Tone, note: &Note, step: u64, delay: u64) {
    match tone.preset {
        Preset::Suitcase | Preset::Stab | Preset::Soft | Preset::Upright
            if on_piano(note.pitch) =>
        {
            add_rhodes(mono, note, &tone.rhodes, step, delay);
        }
        Preset::Pad | Preset::Acid | Preset::Sub if on_piano(note.pitch) => {
            add_synth(mono, note, &tone.synth, step, delay);
        }
        Preset::Mute | Preset::Bell if on_piano(note.pitch) => {
            add_pluck(mono, note, &tone.pluck, step, delay);
        }
        Preset::Eight if on_piano(note.pitch) => add_eight(mono, note, &tone.eight, step, delay),
        Preset::Drums if note.pitch < 8 => add_drum(mono, note, step, delay),
        _ => {}
    }
}

fn finish_for(tone: &Tone, mono: &[f32], fade: bool) -> Vec<f32> {
    let (chorus, tape, tremolo, rate) = match tone.preset {
        Preset::Suitcase | Preset::Stab | Preset::Soft | Preset::Upright => (
            tone.rhodes.chorus,
            tone.rhodes.tape,
            tone.rhodes.tremolo,
            tone.rhodes.tremolo_rate,
        ),
        Preset::Pad | Preset::Acid | Preset::Sub => (tone.synth.chorus, tone.synth.tape, 0.0, 1.0),
        Preset::Mute | Preset::Bell => (tone.pluck.chorus, tone.pluck.tape, 0.0, 1.0),
        Preset::Eight => (0.0, tone.eight.drive * 0.45, 0.0, 1.0),
        Preset::Drums => (0.0, 0.18, 0.0, 1.0),
    };
    finish(mono, chorus, tape, tremolo, rate, fade)
}

pub fn preview_chord(tone: &Tone, pitches: &[u8]) -> Vec<f32> {
    let mut mix: Option<Vec<f32>> = None;
    for &pitch in pitches {
        let pcm = preview(tone, pitch);
        match &mut mix {
            None => mix = Some(pcm),
            Some(buf) => {
                for (sample, add) in buf.iter_mut().zip(&pcm) {
                    *sample += *add;
                }
            }
        }
    }
    let Some(mut buf) = mix else {
        return Vec::new();
    };
    let peak = buf.iter().fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak > 0.9 {
        let scale = 0.9 / peak;
        for sample in &mut buf {
            *sample *= scale;
        }
    }
    buf
}

pub fn preview(tone: &Tone, pitch: u8) -> Vec<f32> {
    let frames = (f64::from(RATE) * PREVIEW_SECONDS).round() as usize;
    let mut mono = vec![0.0; frames];
    let pitch = if tone.preset.is_drums() {
        if pitch < 8 { pitch } else { pitch % 8 }
    } else {
        pitch.clamp(LOW, HIGH)
    };
    let note = Note {
        pitch,
        start: 0,
        length: 1,
    };
    // One step per whole preview, so the timbre is held for 1.5 seconds.
    voice_into(&mut mono, tone, &note, frames as u64, 0);
    finish_for(tone, &mono, true)
}

pub fn place_swung(
    pack: &mut Pack,
    slot: usize,
    tone: &Tone,
    roll: &Roll,
    tempo: f32,
    swing: f32,
) -> Result<(), String> {
    commit_clip(pack, slot, tone, roll, tempo, swing, false)
}

pub fn bounce_loop(
    pack: &mut Pack,
    slot: usize,
    tone: &Tone,
    roll: &Roll,
    tempo: f32,
    swing: f32,
) -> Result<(), String> {
    commit_clip(pack, slot, tone, roll, tempo, swing, true)
}

fn commit_clip(
    pack: &mut Pack,
    slot: usize,
    tone: &Tone,
    roll: &Roll,
    tempo: f32,
    swing: f32,
    bars: bool,
) -> Result<(), String> {
    let pcm = if bars {
        render_bars(tone, roll, tempo, swing)
    } else {
        render_swung(tone, roll, tempo, swing)
    }
    .map_err(|err| err.message())?;
    let clip = Clip {
        name: tone.preset.label().to_string(),
        pcm,
    };
    if slot < kit::MELODIC_SLOTS {
        return pack
            .try_place_melodic(slot, clip)
            .map_err(|err| err.message());
    }
    if slot >= kit::MELODIC_SLOTS + kit::DRUM_SLOTS {
        return Err("A PO-33 has 16 sound slots.".into());
    }
    let drum = slot - kit::MELODIC_SLOTS;
    let Some(hit) =
        (0..kit::PADS).find(|hit| pack.drum(drum).and_then(|kit| kit.get(*hit)).is_none())
    else {
        return Err("That drum slot is full.".into());
    };
    pack.try_place_hit(drum, hit, clip)
        .map_err(|err| err.message())
}

pub fn drum_hits(roll: &Roll) -> Result<Vec<(u8, Vec<f32>)>, RollError> {
    let mut used = [false; 8];
    for note in roll.notes() {
        if note.pitch < 8 {
            used[usize::from(note.pitch)] = true;
        }
    }
    if used.iter().all(|on| !on) {
        return Err(RollError::Empty);
    }
    let mut tone = Tone::new();
    tone.preset = Preset::Drums;
    let mut hits = Vec::new();
    for (pad, on) in used.into_iter().enumerate() {
        if !on {
            continue;
        }
        let mut one = Roll::new();
        one.try_start_pad(pad as u8, 0)?;
        one.try_extend(0, 7)?;
        hits.push((pad as u8, render(&tone, &one, 120.0)?));
    }
    Ok(hits)
}

pub fn bake_to_pads(pack: &mut Pack, slot: usize, roll: &Roll) -> Result<(), String> {
    if !(kit::MELODIC_SLOTS..kit::MELODIC_SLOTS + kit::DRUM_SLOTS).contains(&slot) {
        return Err("To pads needs a drum slot.".into());
    }
    let hits = drum_hits(roll).map_err(|err| err.message())?;
    let clips = hits
        .into_iter()
        .map(|(pad, pcm)| Clip {
            name: DRUM_NAMES[usize::from(pad)].to_string(),
            pcm,
        })
        .collect();
    pack.replace_drum(slot - kit::MELODIC_SLOTS, clips)
        .map_err(|err| err.message())
}

fn add_rhodes(buf: &mut [f32], note: &Note, knobs: &RhodesKnobs, step: u64, delay: u64) {
    let start = u64::from(note.start) * step + delay;
    let end = start + u64::from(note.length) * step;
    if start >= buf.len() as u64 {
        return;
    }
    let hz = midi_hz(note.pitch);
    let mut carrier = 0.0f32;
    let mut modulator = 0.0f32;
    let mut partial = 0.0f32;
    let tone = knobs.tone.clamp(0.0, 1.0);
    let index_peak = 0.35 + tone * 2.8;
    let index_floor = 0.12 + tone * 0.35;
    let decay = knobs.decay.clamp(0.05, 8.0);
    for frame in start..buf.len() as u64 {
        let t = (frame - start) as f32 / RATE as f32;
        let release = if frame < end {
            0.0
        } else {
            (frame - end) as f32 / RATE as f32
        };
        if release > 0.22 {
            break;
        }
        let index = index_floor + (index_peak - index_floor) * (-t / decay).exp();
        carrier = (carrier + hz / RATE as f32).fract();
        modulator = (modulator + hz / RATE as f32).fract();
        partial = (partial + hz * 2.003 / RATE as f32).fract();
        let shaped = (std::f32::consts::TAU * carrier
            + index * (std::f32::consts::TAU * modulator).sin())
        .sin();
        let overtone = (std::f32::consts::TAU * partial).sin() * 0.1;
        let mut sample = shaped + overtone;
        if t < 0.018 {
            let burst = 1.0 - t / 0.018;
            sample += knobs.click.clamp(0.0, 1.0) * burst * noise_at(note.pitch, frame) * 0.35;
        }
        let attack = (t / 0.008).clamp(0.0, 1.0);
        let body = 0.22 + 0.78 * (-t / decay).exp();
        let gate = if release == 0.0 {
            1.0
        } else {
            (-release / 0.12).exp()
        };
        buf[frame as usize] += sample * attack * body * gate * 0.32;
    }
}

fn add_synth(buf: &mut [f32], note: &Note, knobs: &SynthKnobs, step: u64, delay: u64) {
    let start = u64::from(note.start) * step + delay;
    let end = start + u64::from(note.length) * step;
    if start >= buf.len() as u64 {
        return;
    }
    let hz = midi_hz(note.pitch);
    let hz_b = midi_hz((note.pitch as i32 + 12 * knobs.octave_b).clamp(0, 127) as u8)
        * 2.0f32.powf(knobs.detune / 1200.0);
    let mut phase_a = 0.0f32;
    let mut phase_b = 0.0f32;
    let mut filter = Svf::default();
    let attack_len = knobs.attack.clamp(0.001, 4.0);
    let decay = knobs.decay.clamp(0.02, 8.0);
    let sustain = knobs.sustain.clamp(0.0, 1.0);
    for frame in start..buf.len() as u64 {
        let t = (frame - start) as f32 / RATE as f32;
        let release = if frame < end {
            0.0
        } else {
            (frame - end) as f32 / RATE as f32
        };
        if release > 0.22 {
            break;
        }
        let dt_a = hz / RATE as f32;
        let dt_b = hz_b / RATE as f32;
        phase_a = (phase_a + dt_a).fract();
        phase_b = (phase_b + dt_b).fract();
        let mut sample = osc(knobs.wave_a, phase_a, dt_a);
        if knobs.b_mix > 0.0 {
            sample += knobs.b_mix.clamp(0.0, 1.0) * osc(knobs.wave_b, phase_b, dt_b);
        }
        if knobs.noise > 0.0 {
            sample += knobs.noise.clamp(0.0, 1.0) * noise_at(note.pitch, frame);
        }
        let env = (-t / decay).exp();
        let cutoff = (knobs.cutoff * (1.0 + knobs.filter_env.max(0.0) * env)).clamp(40.0, 12000.0);
        sample = filter.low(sample, cutoff, knobs.resonance.clamp(0.0, 1.0));
        let amp = if t < attack_len {
            t / attack_len
        } else {
            sustain + (1.0 - sustain) * (-(t - attack_len) / decay).exp()
        };
        let gate = if release == 0.0 {
            1.0
        } else {
            (-release / 0.12).exp()
        };
        buf[frame as usize] += sample * amp * gate * 0.22;
    }
}

fn osc(wave: Wave, phase: f32, dt: f32) -> f32 {
    match wave {
        Wave::Sine => (std::f32::consts::TAU * phase).sin(),
        Wave::Triangle => 4.0 * (phase - 0.5).abs() - 1.0,
        Wave::Saw => 2.0 * phase - 1.0 - polyblep(phase, dt),
        Wave::Square => {
            let mut sample = if phase < 0.5 { 1.0 } else { -1.0 };
            sample += polyblep(phase, dt);
            sample -= polyblep((phase + 0.5).fract(), dt);
            sample
        }
    }
}

fn polyblep(phase: f32, dt: f32) -> f32 {
    if dt <= 0.0 {
        return 0.0;
    }
    if phase < dt {
        let x = phase / dt;
        2.0 * x - x * x - 1.0
    } else if phase > 1.0 - dt {
        let x = (phase - 1.0) / dt;
        x * x + 2.0 * x + 1.0
    } else {
        0.0
    }
}

#[derive(Default)]
struct Svf {
    ic1eq: f32,
    ic2eq: f32,
}

impl Svf {
    fn low(&mut self, input: f32, cutoff: f32, resonance: f32) -> f32 {
        let g = (std::f32::consts::PI * cutoff / RATE as f32).tan();
        let q = 0.5 + resonance * 6.0;
        let k = 1.0 / q;
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        let a3 = g * a2;
        let v3 = input - self.ic2eq;
        let v1 = a1 * self.ic1eq + a2 * v3;
        let v2 = self.ic2eq + a2 * self.ic1eq + a3 * v3;
        self.ic1eq = 2.0 * v1 - self.ic1eq;
        self.ic2eq = 2.0 * v2 - self.ic2eq;
        if !v2.is_finite() || v2.abs() > 2.0 {
            self.ic1eq = 0.0;
            self.ic2eq = 0.0;
            return v2.clamp(-1.0, 1.0);
        }
        v2
    }
}

fn finish(
    mono: &[f32],
    chorus: f32,
    tape: f32,
    tremolo: f32,
    tremolo_hz: f32,
    fade_end: bool,
) -> Vec<f32> {
    let mut shaped = Vec::with_capacity(mono.len());
    let depth = tremolo.clamp(0.0, 1.0);
    let rate = tremolo_hz.clamp(0.2, 12.0);
    for (frame, sample) in mono.iter().copied().enumerate() {
        let wobble = (std::f32::consts::TAU * rate * frame as f32 / RATE as f32).sin();
        let gain = 1.0 - depth * 0.5 * (1.0 - wobble);
        shaped.push(sample * gain);
    }
    let mut stereo = chorus_stereo(&shaped, chorus.clamp(0.0, 1.0));
    let drive = 1.0 + tape.clamp(0.0, 1.0) * 5.0;
    let cutoff = 14000.0 - tape.clamp(0.0, 1.0) * 9000.0;
    let coeff = 1.0 - (-std::f32::consts::TAU * cutoff / RATE as f32).exp();
    let norm = drive.tanh().max(0.001);
    let mut low_l = 0.0f32;
    let mut low_r = 0.0f32;
    for frame in stereo.chunks_mut(2) {
        low_l += coeff * (tape_curve(frame[0], drive, norm) - low_l);
        low_r += coeff * (tape_curve(frame[1], drive, norm) - low_r);
        frame[0] = low_l;
        frame[1] = low_r;
    }
    if fade_end {
        let fade = (RATE as usize / 200).min(stereo.len() / 2);
        if fade > 0 {
            let frames = stereo.len() / 2;
            for i in 0..fade {
                let gain = 1.0 - i as f32 / fade as f32;
                let at = frames - fade + i;
                stereo[at * 2] *= gain;
                stereo[at * 2 + 1] *= gain;
            }
        }
    }
    peak_limit(&mut stereo, 0.9);
    stereo
}

fn peak_limit(stereo: &mut [f32], limit: f32) {
    let peak = stereo
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak > limit {
        let gain = limit / peak;
        for sample in stereo.iter_mut() {
            *sample *= gain;
        }
    }
    for sample in stereo {
        if !sample.is_finite() {
            *sample = 0.0;
        }
    }
}

fn tape_curve(sample: f32, drive: f32, norm: f32) -> f32 {
    (sample * drive).tanh() / norm
}

fn chorus_stereo(mono: &[f32], mix: f32) -> Vec<f32> {
    if mix <= 0.0 {
        let mut stereo = Vec::with_capacity(mono.len() * 2);
        for sample in mono {
            stereo.push(*sample);
            stereo.push(*sample);
        }
        return stereo;
    }
    let mut line_l = vec![0.0; 2048];
    let mut line_r = vec![0.0; 2048];
    let mut write = 0usize;
    let mut stereo = Vec::with_capacity(mono.len() * 2);
    for (frame, sample) in mono.iter().copied().enumerate() {
        let t = frame as f32 / RATE as f32;
        let lfo_l = (std::f32::consts::TAU * 0.55 * t).sin();
        let lfo_r = (std::f32::consts::TAU * 0.55 * t + std::f32::consts::PI).sin();
        let delay_l = (0.018 + 0.004 * lfo_l) * RATE as f32;
        let delay_r = (0.020 + 0.004 * lfo_r) * RATE as f32;
        let wet_l = delay_read(&line_l, write, delay_l);
        let wet_r = delay_read(&line_r, write, delay_r);
        line_l[write] = sample;
        line_r[write] = sample;
        write = (write + 1) % line_l.len();
        stereo.push(sample * (1.0 - mix) + wet_l * mix);
        stereo.push(sample * (1.0 - mix) + wet_r * mix);
    }
    stereo
}

fn delay_read(buf: &[f32], write: usize, delay: f32) -> f32 {
    let n = buf.len() as f32;
    let pos = (write as f32 - delay).rem_euclid(n);
    let i0 = pos.floor() as usize % buf.len();
    let i1 = (i0 + 1) % buf.len();
    let frac = pos - pos.floor();
    buf[i0] * (1.0 - frac) + buf[i1] * frac
}

fn midi_hz(pitch: u8) -> f32 {
    440.0 * 2.0f32.powf((f32::from(pitch) - 69.0) / 12.0)
}

fn noise_at(pitch: u8, frame: u64) -> f32 {
    let mut n = (frame as u32)
        .wrapping_mul(1_664_525)
        .wrapping_add(u32::from(pitch).wrapping_mul(1_013_904_223));
    n ^= n >> 16;
    (n & 65_535) as f32 / 32_768.0 - 1.0
}

fn add_pluck(buf: &mut [f32], note: &Note, knobs: &PluckKnobs, step: u64, delay: u64) {
    let start = u64::from(note.start) * step + delay;
    if start >= buf.len() as u64 {
        return;
    }
    let end = start + u64::from(note.length) * step;
    let hz = midi_hz(note.pitch.max(24));
    let period = (RATE as f32 / hz).round().clamp(8.0, 2048.0) as usize;
    let mute = knobs.mute.clamp(0.0, 1.0);
    let tone = knobs.tone.clamp(0.0, 1.0);
    let decay = knobs.decay.clamp(0.05, 4.0);
    let damp = (0.55 - tone * 0.45 + mute * 0.35).clamp(0.05, 0.95);
    let loss = 0.992 + (1.0 - mute) * 0.006;
    let mut line = vec![0.0f32; period];
    let burst = period.min(32 + ((1.0 - mute) * 24.0) as usize);
    for index in 0..burst {
        line[index % period] = noise_at(note.pitch, start + index as u64) * 0.8;
    }
    let mut cursor = 0usize;
    let mut prev = 0.0f32;
    for frame in start..buf.len() as u64 {
        let t = (frame - start) as f32 / RATE as f32;
        let release = if frame < end {
            0.0
        } else {
            (frame - end) as f32 / RATE as f32
        };
        if release > 0.15 {
            break;
        }
        let current = line[cursor];
        let next = (current * (1.0 - damp) + prev * damp) * loss;
        line[cursor] = next;
        prev = current;
        cursor = (cursor + 1) % period;
        let amp = (-t / decay).exp();
        let choke = (-t * mute * 6.0).exp();
        let gate = if release == 0.0 {
            1.0
        } else {
            (-release / 0.05).exp()
        };
        buf[frame as usize] += next * amp * choke * gate * 0.8;
    }
}

fn add_eight(buf: &mut [f32], note: &Note, knobs: &EightKnobs, step: u64, delay: u64) {
    let start = u64::from(note.start) * step + delay;
    if start >= buf.len() as u64 {
        return;
    }
    let end = start + u64::from(note.length) * step;
    let base = midi_hz(note.pitch);
    let punch = knobs.punch.clamp(0.0, 1.0);
    let decay = knobs.decay.clamp(0.05, 4.0);
    let click = knobs.click.clamp(0.0, 1.0);
    let drive = 1.0 + knobs.drive.clamp(0.0, 1.0) * 6.0;
    let norm = drive.tanh().max(0.001);
    let mut phase = 0.0f32;
    for frame in start..buf.len() as u64 {
        let t = (frame - start) as f32 / RATE as f32;
        let release = if frame < end {
            0.0
        } else {
            (frame - end) as f32 / RATE as f32
        };
        if release > decay.max(0.05) {
            break;
        }
        let glide = (-t / 0.04).exp();
        let hz = base * (1.0 + punch * 1.5 * glide);
        phase = (phase + hz / RATE as f32).fract();
        let mut sample = (std::f32::consts::TAU * phase).sin();
        if t < 0.008 {
            let burst = 1.0 - t / 0.008;
            sample += click * burst * noise_at(note.pitch, frame) * 0.5;
        }
        sample = (sample * drive).tanh() / norm;
        let amp = (-t / decay).exp();
        let gate = if release == 0.0 {
            1.0
        } else {
            (-release / 0.05).exp()
        };
        buf[frame as usize] += sample * amp * gate * 0.4;
    }
}

fn add_drum(buf: &mut [f32], note: &Note, step: u64, delay: u64) {
    let pad = note.pitch;
    if pad >= 8 {
        return;
    }
    let start = u64::from(note.start) * step + delay;
    if start >= buf.len() as u64 {
        return;
    }
    let end = start + u64::from(note.length) * step;
    let ring = match pad {
        0 => 0.45,
        1 => 0.22,
        2 => 0.05,
        3 => 0.40,
        4 => 0.18,
        5 => 0.07,
        6 => 0.09,
        _ => 0.16,
    };
    let mut phase = 0.0f32;
    let mut dull = 0.0f32;
    for frame in start..buf.len() as u64 {
        let t = (frame - start) as f32 / RATE as f32;
        let past = if frame < end {
            0.0
        } else {
            (frame - end) as f32 / RATE as f32
        };
        if past > ring {
            break;
        }
        let n = noise_at(pad, frame);
        let sample = match pad {
            0 => {
                let hz = 48.0 + 130.0 * (-t / 0.045).exp();
                phase = (phase + hz / RATE as f32).fract();
                let body = (std::f32::consts::TAU * phase).sin();
                let click = if t < 0.004 {
                    n * (1.0 - t / 0.004)
                } else {
                    0.0
                };
                (body * 0.9 + click * 0.35) * (-t / 0.28).exp()
            }
            1 => {
                phase = (phase + 180.0 / RATE as f32).fract();
                let body = (std::f32::consts::TAU * phase).sin() * (-t / 0.08).exp();
                body * 0.4 + n * (-t / 0.16).exp() * 0.55
            }
            2 | 3 => {
                dull += 0.15 * (n - dull);
                let decay = if pad == 2 { 0.035 } else { 0.28 };
                (n - dull) * (-t / decay).exp() * 0.45
            }
            4 => {
                let cluster = if t < 0.025 {
                    n * (t * 90.0).sin().abs()
                } else {
                    n * 0.4
                };
                cluster * (-t / 0.12).exp() * 0.7
            }
            5 => {
                let hz = if t < 0.008 { 980.0 } else { 420.0 };
                phase = (phase + hz / RATE as f32).fract();
                ((std::f32::consts::TAU * phase).sin() * 0.6 + n * 0.2) * (-t / 0.04).exp()
            }
            6 => {
                dull += 0.4 * (n - dull);
                let grain =
                    (n - dull) * (0.5 + 0.5 * (t * 40.0 * std::f32::consts::TAU).sin().abs());
                grain * (-t / 0.07).exp() * 0.5
            }
            _ => {
                phase = (phase + 640.0 / RATE as f32).fract();
                ((std::f32::consts::TAU * phase).sin() * 0.55 + n * 0.25) * (-t / 0.1).exp()
            }
        };
        let gate = if past == 0.0 {
            1.0
        } else {
            (-past / 0.03).exp()
        };
        buf[frame as usize] += sample * gate;
    }
}

#[derive(Clone, Debug)]
struct Edit {
    slot: usize,
    roll: Roll,
}

#[derive(Clone, Debug)]
pub struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl History {
    pub fn new() -> Self {
        Self {
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }

    #[cfg(test)]
    pub fn undo_count(&self) -> usize {
        self.undo.len()
    }

    pub fn push(&mut self, slot: usize, before: Roll) {
        self.redo.clear();
        self.undo.push(Edit { slot, roll: before });
        if self.undo.len() > 32 {
            self.undo.remove(0);
        }
    }

    pub fn undo(&mut self, clips: &mut [ClipDraft]) -> Option<usize> {
        let edit = self.undo.pop()?;
        let slot = edit.slot;
        let Some(clip) = clips.get_mut(slot) else {
            self.undo.push(edit);
            return None;
        };
        let current = std::mem::replace(&mut clip.roll, edit.roll);
        self.redo.push(Edit {
            slot,
            roll: current,
        });
        Some(slot)
    }

    pub fn redo(&mut self, clips: &mut [ClipDraft]) -> Option<usize> {
        let edit = self.redo.pop()?;
        let slot = edit.slot;
        let Some(clip) = clips.get_mut(slot) else {
            self.redo.push(edit);
            return None;
        };
        let current = std::mem::replace(&mut clip.roll, edit.roll);
        self.undo.push(Edit {
            slot,
            roll: current,
        });
        Some(slot)
    }
}

const CLIPS_VERSION: u32 = 1;

#[derive(Serialize, Deserialize)]
struct ClipsFile {
    version: u32,
    tempo: f32,
    swing: f32,
    slots: Vec<ClipDraft>,
}

pub fn write_clips(
    dir: &Path,
    tempo: f32,
    swing: f32,
    clips: &[ClipDraft; 16],
) -> Result<(), String> {
    let text = clips_json(tempo, swing, clips)?;
    let path = dir.join("clips.json");
    std::fs::write(&path, text).map_err(|err| format!("Could not write {}: {err}", path.display()))
}

pub fn read_clips(path: &Path) -> Result<(f32, f32, [ClipDraft; 16]), String> {
    let text = std::fs::read_to_string(path)
        .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    parse_clips(&text)
}

fn clips_json(tempo: f32, swing: f32, clips: &[ClipDraft; 16]) -> Result<String, String> {
    let file = ClipsFile {
        version: CLIPS_VERSION,
        tempo,
        swing,
        slots: clips.to_vec(),
    };
    serde_json::to_string_pretty(&file).map_err(|err| format!("Could not write clips.json: {err}"))
}

fn parse_clips(text: &str) -> Result<(f32, f32, [ClipDraft; 16]), String> {
    let mut file: ClipsFile =
        serde_json::from_str(text).map_err(|err| format!("Could not read clips.json: {err}"))?;
    if file.version != CLIPS_VERSION {
        return Err("That clips file is not this version.".into());
    }
    if file.slots.len() != 16 {
        return Err("A clips file has 16 slots.".into());
    }
    for clip in &mut file.slots {
        sanitize(&mut clip.roll)?;
    }
    let slots = file
        .slots
        .try_into()
        .map_err(|_| "A clips file has 16 slots.".to_string())?;
    Ok((
        file.tempo.clamp(70.0, 140.0),
        file.swing.clamp(0.5, 0.66),
        slots,
    ))
}

fn sanitize(roll: &mut Roll) -> Result<(), String> {
    roll.notes.retain(|note| {
        note.length >= 1
            && note.start < STEPS
            && u16::from(note.start) + u16::from(note.length) <= u16::from(STEPS)
            && note.pitch <= 127
    });
    if roll.notes.len() > MAX_NOTES {
        roll.notes.truncate(MAX_NOTES);
    }
    if simultaneous(&roll.notes) > MAX_VOICES {
        return Err("A clip has more than eight notes at once.".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kit::MEMORY_FRAMES;

    fn suitcase() -> Tone {
        Tone::new()
    }

    fn with_preset(preset: Preset) -> Tone {
        let mut tone = Tone::new();
        tone.preset = preset;
        tone.apply_preset();
        tone
    }

    fn one_step(pitch: u8, step: u8) -> Roll {
        let mut roll = Roll::new();
        roll.try_start(pitch, step).unwrap();
        roll
    }

    #[test]
    fn suitcase_preview_is_stereo_finite_and_audible() {
        let pcm = preview(&suitcase(), 60);
        let frames = (f64::from(RATE) * PREVIEW_SECONDS).round() as usize;
        assert_eq!(pcm.len(), frames * 2);
        assert!(pcm.iter().all(|sample| sample.is_finite()));
        assert!(pcm.iter().any(|sample| sample.abs() > 0.01));
        let again = preview(&suitcase(), 60);
        assert_eq!(pcm, again);
    }

    #[test]
    fn pad_starts_quieter_than_acid() {
        let mut roll = Roll::new();
        roll.try_start(60, 0).unwrap();
        roll.try_extend(0, 8).unwrap();
        let pad = render(&with_preset(Preset::Pad), &roll, 100.0).unwrap();
        let acid = render(&with_preset(Preset::Acid), &roll, 100.0).unwrap();
        let frames = RATE as usize / 20;
        let pad_mean = mean_abs(&pad, frames);
        let acid_mean = mean_abs(&acid, frames);
        assert!(pad_mean < acid_mean, "pad {pad_mean} acid {acid_mean}");
    }

    #[test]
    fn a_chord_lands_on_the_first_empty_step_or_not_at_all() {
        let mut roll = Roll::new();
        roll.place_chord(&[48, 51, 55], 0, 1).unwrap();
        assert_eq!(roll.notes().len(), 3);
        assert_eq!(roll.first_empty_step(), Some(1));
        let before = roll.clone();
        assert!(matches!(
            roll.place_chord(&[60, 61, 62, 63, 64, 65, 66, 67, 68], 1, 1),
            Err(RollError::TooManyAtOnce)
        ));
        assert_eq!(roll, before);
    }

    #[test]
    fn a_chord_differs_from_one_note() {
        let one = one_step(48, 0);
        let mut chord = Roll::new();
        chord.try_start(48, 0).unwrap();
        chord.try_start(51, 0).unwrap();
        let tone = suitcase();
        let alone = render(&tone, &one, 86.0).unwrap();
        let both = render(&tone, &chord, 86.0).unwrap();
        assert_ne!(alone, both);
    }

    #[test]
    fn a_later_sixteenth_is_silent_at_the_start() {
        let roll = one_step(60, 8);
        let pcm = render(&with_preset(Preset::Acid), &roll, 120.0).unwrap();
        let step = step_frames(120.0) as usize;
        assert!(pcm[..step * 2].iter().all(|sample| *sample == 0.0));
        assert!(pcm[step * 2..].iter().any(|sample| sample.abs() > 0.001));
    }

    #[test]
    fn minor_nine_stamp_and_the_ninth_voice() {
        let mut roll = Roll::new();
        roll.stamp_minor9(48).unwrap();
        assert_eq!(roll.notes().len(), 4);
        assert!(
            roll.notes()
                .iter()
                .all(|note| note.start == 0 && note.length == 8)
        );
        assert!(roll.remove_covering(48, 0));
        assert_eq!(roll.notes().len(), 3);

        let mut full = Roll::new();
        for pitch in 0..8 {
            full.try_start(LOW + pitch, 0).unwrap();
        }
        let err = full.try_start(LOW + 8, 0).unwrap_err();
        assert_eq!(err, RollError::TooManyAtOnce);
        assert_eq!(full.notes().len(), 8);
        assert_eq!(err.message(), "Eight notes can sound at once.");
    }

    #[test]
    fn placing_moves_the_bar_and_keeps_the_pack_on_a_refusal() {
        let mut pack = Pack::new();
        let err = place_swung(&mut pack, 0, &suitcase(), &Roll::new(), 86.0, 0.5).unwrap_err();
        assert!(err.contains("Draw"), "{err}");
        assert_eq!(pack.frames(), 0);

        let mut roll = Roll::new();
        roll.stamp_minor7(48).unwrap();
        place_swung(&mut pack, 0, &suitcase(), &roll, 86.0, 0.5).unwrap();
        let frames = pack.frames();
        assert!(frames > 0);
        assert!(pack.melodic(0).is_some());

        let mut crowded = Pack::new();
        crowded
            .try_place_melodic(
                1,
                Clip {
                    name: "full".into(),
                    pcm: vec![0.0; (MEMORY_FRAMES as usize - 1_000) * 2],
                },
            )
            .unwrap();
        let before = crowded.frames();
        let mut long = Roll::new();
        long.try_start(36, 0).unwrap();
        long.try_extend(0, STEPS - 1).unwrap();
        let err =
            place_swung(&mut crowded, 0, &with_preset(Preset::Sub), &long, 70.0, 0.5).unwrap_err();
        assert!(err.contains("is left"), "{err}");
        assert_eq!(crowded.frames(), before);
        assert!(crowded.melodic(0).is_none());
    }

    fn mean_abs(pcm: &[f32], frames: usize) -> f32 {
        let take = frames.min(pcm.len() / 2);
        let sum: f32 = pcm[..take * 2].iter().map(|sample| sample.abs()).sum();
        sum / (take * 2) as f32
    }

    fn audible(preset: Preset) {
        let mut roll = Roll::new();
        roll.try_start(48, 0).unwrap();
        let tone = with_preset(preset);
        let pcm = render(&tone, &roll, 90.0).unwrap();
        assert!(pcm.iter().all(|sample| sample.is_finite()), "{preset:?}");
        assert!(
            pcm.iter().any(|sample| sample.abs() > 0.01),
            "{preset:?} was silent"
        );
        assert_eq!(pcm, render(&tone, &roll, 90.0).unwrap());
    }

    #[test]
    fn upright_mute_and_808_are_finite_and_repeatable() {
        audible(Preset::Upright);
        audible(Preset::Mute);
        audible(Preset::Eight);
    }

    #[test]
    fn an_808_that_starts_later_is_silent_on_the_first_sixteenth() {
        let mut roll = Roll::new();
        roll.try_start(36, 4).unwrap();
        let pcm = render(&with_preset(Preset::Eight), &roll, 100.0).unwrap();
        let step = step_frames(100.0) as usize;
        assert!(pcm[..step * 2].iter().all(|sample| *sample == 0.0));
        assert!(pcm[step * 2..].iter().any(|sample| sample.abs() > 0.001));
    }

    #[test]
    fn swing_at_center_matches_straight_and_a_shuffle_stays_in_two_bars() {
        let mut roll = Roll::new();
        roll.try_start(48, 1).unwrap();
        let tone = with_preset(Preset::Sub);
        let straight = render(&tone, &roll, 100.0).unwrap();
        let half = render_swung(&tone, &roll, 100.0, 0.5).unwrap();
        assert_eq!(straight, half);
        let bars = render_bars(&tone, &roll, 100.0, 0.5).unwrap();
        let shuffled = render_bars(&tone, &roll, 100.0, 0.66).unwrap();
        let frames = bar_frames(100.0) as usize;
        assert_eq!(bars.len(), frames * 2);
        assert_eq!(shuffled.len(), frames * 2);
        assert_ne!(bars, shuffled);
        assert!(shuffled.iter().all(|sample| sample.is_finite()));
        let step = step_frames(100.0) as usize;
        let delay = swing_offset(0.66, step as u64, 1) as usize;
        assert!(delay > 0);
        assert!(
            shuffled[step * 2..step * 2 + delay * 2]
                .iter()
                .all(|sample| *sample == 0.0)
        );
    }

    #[test]
    fn moving_changes_the_note_and_draw_still_lengthens() {
        let mut roll = Roll::new();
        roll.try_start(60, 4).unwrap();
        roll.try_shift(&[0], 2, -2, LOW, HIGH).unwrap();
        assert_eq!(roll.notes()[0].start, 6);
        assert_eq!(roll.notes()[0].pitch, 58);
        let mut drawn = Roll::new();
        drawn.try_start(60, 0).unwrap();
        drawn.try_extend(0, 3).unwrap();
        assert_eq!(drawn.notes()[0].start, 0);
        assert_eq!(drawn.notes()[0].pitch, 60);
        assert_eq!(drawn.notes()[0].length, 4);
    }

    #[test]
    fn undo_restores_each_gesture_and_stops_at_32() {
        let mut clips: [ClipDraft; 16] = std::array::from_fn(|_| ClipDraft::default());
        let mut history = History::new();
        let before = clips[0].roll.clone();
        clips[0].roll.try_start(60, 0).unwrap();
        clips[0].roll.try_extend(0, 4).unwrap();
        history.push(0, before);
        let after_drag = clips[0].roll.clone();
        let before_second = clips[0].roll.clone();
        clips[0].roll.try_start(64, 8).unwrap();
        history.push(0, before_second);
        assert_eq!(history.undo_count(), 2);
        history.undo(&mut clips);
        assert_eq!(clips[0].roll, after_drag);
        history.undo(&mut clips);
        assert!(clips[0].roll.is_empty());
        history.redo(&mut clips);
        assert_eq!(clips[0].roll, after_drag);

        let mut capped = History::new();
        let mut roll = Roll::new();
        for step in 0..33 {
            let before = roll.clone();
            roll.try_start(LOW + (step % 8) as u8, (step % 32) as u8)
                .unwrap();
            capped.push(0, before);
        }
        assert_eq!(capped.undo_count(), 32);
    }

    #[test]
    fn two_clips_mix_into_something_neither_is_alone() {
        let mut bass = ClipDraft::default();
        bass.tone = with_preset(Preset::Sub);
        bass.roll.try_start(36, 0).unwrap();
        let mut stab = ClipDraft::default();
        stab.tone = with_preset(Preset::Stab);
        stab.roll.try_start(60, 4).unwrap();
        let mixed = mix_bars(&[bass.clone(), stab.clone()], 90.0, 0.5).unwrap();
        let only_bass = mix_bars(&[bass], 90.0, 0.5).unwrap();
        let only_stab = mix_bars(&[stab], 90.0, 0.5).unwrap();
        assert_ne!(mixed, only_bass);
        assert_ne!(mixed, only_stab);
        assert_eq!(mixed.len(), bar_frames(90.0) as usize * 2);
        assert!(mix_bars(&[], 90.0, 0.5).is_err());
    }

    #[test]
    fn to_pads_keeps_rack_order_and_bounce_is_one_loop() {
        let mut roll = Roll::new();
        roll.try_start_pad(4, 8).unwrap();
        roll.try_start_pad(0, 0).unwrap();
        roll.try_start_pad(2, 4).unwrap();
        let hits = drum_hits(&roll).unwrap();
        assert_eq!(
            hits.iter().map(|(pad, _)| *pad).collect::<Vec<_>>(),
            vec![0, 2, 4]
        );
        assert!(hits.iter().all(|(_, pcm)| {
            pcm.len() % 2 == 0 && pcm.iter().any(|sample| sample.abs() > 0.01)
        }));

        let mut pack = Pack::new();
        bake_to_pads(&mut pack, 8, &roll).unwrap();
        let kit = pack.drum(0).unwrap();
        assert_eq!(kit.hit_count(), 3);
        assert_eq!(kit.get(0).unwrap().name, "Kick");
        assert_eq!(kit.get(1).unwrap().name, "Hat");
        assert_eq!(kit.get(2).unwrap().name, "Clap");
        assert!(kit.get(3).is_none());

        let tone = with_preset(Preset::Drums);
        let bounced = render_bars(&tone, &roll, 100.0, 0.5).unwrap();
        assert_eq!(bounced.len(), bar_frames(100.0) as usize * 2);
        bounce_loop(&mut pack, 0, &tone, &roll, 100.0, 0.5).unwrap();
        assert!(pack.melodic(0).is_some());
        assert_eq!(pack.melodic(0).unwrap().frames(), bar_frames(100.0));
    }

    #[test]
    fn a_bake_past_forty_seconds_changes_nothing() {
        let mut pack = Pack::new();
        pack.try_place_hit(
            0,
            0,
            Clip {
                name: "keep".into(),
                pcm: vec![0.1; 2_000],
            },
        )
        .unwrap();
        let room = MEMORY_FRAMES - pack.frames() - 1_000;
        pack.try_place_melodic(
            1,
            Clip {
                name: "full".into(),
                pcm: vec![0.0; room as usize * 2],
            },
        )
        .unwrap();
        let before = pack.frames();
        let mut roll = Roll::new();
        roll.try_start_pad(0, 0).unwrap();
        roll.try_start_pad(1, 4).unwrap();
        let err = bake_to_pads(&mut pack, 8, &roll).unwrap_err();
        assert!(err.contains("is left"), "{err}");
        assert_eq!(pack.frames(), before);
        assert_eq!(pack.drum(0).unwrap().get(0).unwrap().name, "keep");

        let mut loop_roll = Roll::new();
        loop_roll.try_start(36, 0).unwrap();
        loop_roll.try_extend(0, STEPS - 1).unwrap();
        let err = bounce_loop(
            &mut pack,
            0,
            &with_preset(Preset::Sub),
            &loop_roll,
            70.0,
            0.5,
        )
        .unwrap_err();
        assert!(err.contains("is left"), "{err}");
        assert_eq!(pack.frames(), before);
        assert!(pack.melodic(0).is_none());
    }
}
