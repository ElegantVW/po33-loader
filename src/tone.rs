use crate::kit::{self, Clip, Pack, RATE};

/// Lowest drawn pitch: C2.
pub const LOW: u8 = 36;
/// Highest drawn pitch: C5.
pub const HIGH: u8 = 72;
pub const STEPS: u8 = 32;
const MAX_VOICES: usize = 8;
const MAX_NOTES: usize = 64;
const PREVIEW_SECONDS: f64 = 1.5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Note {
    pub pitch: u8,
    pub start: u8,
    pub length: u8,
}

#[derive(Clone, Debug)]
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
        self.notes.iter().any(|note| note_covers(note, pitch, step))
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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Suitcase,
    Stab,
    Soft,
    Pad,
    Acid,
    Sub,
}

impl Preset {
    pub const ALL: [Preset; 6] = [
        Preset::Suitcase,
        Preset::Stab,
        Preset::Soft,
        Preset::Pad,
        Preset::Acid,
        Preset::Sub,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Preset::Suitcase => "Suitcase",
            Preset::Stab => "Stab",
            Preset::Soft => "Soft",
            Preset::Pad => "Pad",
            Preset::Acid => "Acid",
            Preset::Sub => "Sub",
        }
    }

    pub fn is_rhodes(self) -> bool {
        matches!(self, Preset::Suitcase | Preset::Stab | Preset::Soft)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

#[derive(Clone, Copy, Debug)]
pub struct RhodesKnobs {
    pub tone: f32,
    pub click: f32,
    pub tremolo: f32,
    pub tremolo_rate: f32,
    pub chorus: f32,
    pub tape: f32,
    pub decay: f32,
}

#[derive(Clone, Copy, Debug)]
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

pub struct Tone {
    pub preset: Preset,
    pub rhodes: RhodesKnobs,
    pub synth: SynthKnobs,
}

impl Tone {
    pub fn new() -> Self {
        let mut tone = Self {
            preset: Preset::Suitcase,
            rhodes: rhodes_suitcase(),
            synth: synth_pad(),
        };
        tone.apply_preset();
        tone
    }

    pub fn apply_preset(&mut self) {
        match self.preset {
            Preset::Suitcase => self.rhodes = rhodes_suitcase(),
            Preset::Stab => self.rhodes = rhodes_stab(),
            Preset::Soft => self.rhodes = rhodes_soft(),
            Preset::Pad => self.synth = synth_pad(),
            Preset::Acid => self.synth = synth_acid(),
            Preset::Sub => self.synth = synth_sub(),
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

pub fn step_frames(tempo: f32) -> u64 {
    let tempo = f64::from(tempo).clamp(70.0, 140.0);
    (f64::from(RATE) * 60.0 / tempo / 4.0).round() as u64
}

fn tail_frames() -> u64 {
    (f64::from(RATE) * 0.2).round() as u64
}

fn clip_frames(roll: &Roll, tempo: f32) -> u64 {
    let step = step_frames(tempo);
    let last = roll
        .notes
        .iter()
        .map(|note| u64::from(note.start) + u64::from(note.length))
        .max()
        .unwrap_or(0);
    (last * step + tail_frames()).min(8 * u64::from(RATE))
}

pub fn render(tone: &Tone, roll: &Roll, tempo: f32) -> Result<Vec<f32>, RollError> {
    if roll.is_empty() {
        return Err(RollError::Empty);
    }
    let frames = clip_frames(roll, tempo) as usize;
    let mut mono = vec![0.0; frames];
    let step = step_frames(tempo);
    if tone.preset.is_rhodes() {
        for note in roll.notes() {
            add_rhodes(&mut mono, note, &tone.rhodes, step);
        }
        Ok(finish(
            &mono,
            tone.rhodes.chorus,
            tone.rhodes.tape,
            tone.rhodes.tremolo,
            tone.rhodes.tremolo_rate,
        ))
    } else {
        for note in roll.notes() {
            add_synth(&mut mono, note, &tone.synth, step);
        }
        Ok(finish(&mono, tone.synth.chorus, tone.synth.tape, 0.0, 1.0))
    }
}

pub fn preview(tone: &Tone, pitch: u8) -> Vec<f32> {
    let frames = (f64::from(RATE) * PREVIEW_SECONDS).round() as usize;
    let mut mono = vec![0.0; frames];
    let note = Note {
        pitch: pitch.clamp(LOW, HIGH),
        start: 0,
        length: 1,
    };
    // One step per whole preview, so the timbre is held for 1.5 seconds.
    let step = frames as u64;
    if tone.preset.is_rhodes() {
        add_rhodes(&mut mono, &note, &tone.rhodes, step);
        finish(
            &mono,
            tone.rhodes.chorus,
            tone.rhodes.tape,
            tone.rhodes.tremolo,
            tone.rhodes.tremolo_rate,
        )
    } else {
        add_synth(&mut mono, &note, &tone.synth, step);
        finish(&mono, tone.synth.chorus, tone.synth.tape, 0.0, 1.0)
    }
}

pub fn place_roll(
    pack: &mut Pack,
    slot: usize,
    tone: &Tone,
    roll: &Roll,
    tempo: f32,
) -> Result<(), String> {
    let pcm = render(tone, roll, tempo).map_err(|err| err.message())?;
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

fn add_rhodes(buf: &mut [f32], note: &Note, knobs: &RhodesKnobs, step: u64) {
    let start = u64::from(note.start) * step;
    let end = (u64::from(note.start) + u64::from(note.length)) * step;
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

fn add_synth(buf: &mut [f32], note: &Note, knobs: &SynthKnobs, step: u64) {
    let start = u64::from(note.start) * step;
    let end = (u64::from(note.start) + u64::from(note.length)) * step;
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

fn finish(mono: &[f32], chorus: f32, tape: f32, tremolo: f32, tremolo_hz: f32) -> Vec<f32> {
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
    let peak = stereo
        .iter()
        .fold(0.0f32, |peak, sample| peak.max(sample.abs()));
    if peak > 0.9 {
        let gain = 0.9 / peak;
        for sample in &mut stereo {
            *sample *= gain;
        }
    }
    for sample in &mut stereo {
        if !sample.is_finite() {
            *sample = 0.0;
        }
    }
    stereo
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
        let err = place_roll(&mut pack, 0, &suitcase(), &Roll::new(), 86.0).unwrap_err();
        assert!(err.contains("Draw"), "{err}");
        assert_eq!(pack.frames(), 0);

        let mut roll = Roll::new();
        roll.stamp_minor7(48).unwrap();
        place_roll(&mut pack, 0, &suitcase(), &roll, 86.0).unwrap();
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
        let err = place_roll(&mut crowded, 0, &with_preset(Preset::Sub), &long, 70.0).unwrap_err();
        assert!(err.contains("is left"), "{err}");
        assert_eq!(crowded.frames(), before);
        assert!(crowded.melodic(0).is_none());
    }

    fn mean_abs(pcm: &[f32], frames: usize) -> f32 {
        let take = frames.min(pcm.len() / 2);
        let sum: f32 = pcm[..take * 2].iter().map(|sample| sample.abs()).sum();
        sum / (take * 2) as f32
    }
}
