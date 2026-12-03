use std::fs::File;
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use audioadapter_buffers::direct::InterleavedSlice;
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{FromSample, Sample, SampleFormat, StreamConfig};
use rubato::audioadapter::Adapter;
use rubato::{Fft, FixedSync, Resampler};
use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as AudioError;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::MetadataOptions;

pub struct Share {
    stop: Arc<AtomicBool>,
    looping: AtomicBool,
    played: AtomicU64,
    total: AtomicU64,
    rate: AtomicU64,
    phase: AtomicU64,
    message: Mutex<String>,
}

const PHASE_IDLE: u64 = 0;
const PHASE_PREPARING: u64 = 1;
const PHASE_PLAYING: u64 = 2;
const PHASE_DONE: u64 = 3;
const PHASE_FAILED: u64 = 4;

impl Share {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            stop: Arc::new(AtomicBool::new(false)),
            looping: AtomicBool::new(false),
            played: AtomicU64::new(0),
            total: AtomicU64::new(0),
            rate: AtomicU64::new(0),
            phase: AtomicU64::new(PHASE_IDLE),
            message: Mutex::new(String::new()),
        })
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            phase: self.phase.load(Ordering::Relaxed),
            played: self.played.load(Ordering::Relaxed),
            total: self.total.load(Ordering::Relaxed),
            rate: self.rate.load(Ordering::Relaxed),
            looping: self.looping.load(Ordering::Relaxed),
            message: self.message.lock().map(|m| m.clone()).unwrap_or_default(),
        }
    }

    fn set_phase(&self, phase: u64) {
        self.phase.store(phase, Ordering::Relaxed);
    }

    fn fail(&self, message: String) {
        if let Ok(mut slot) = self.message.lock() {
            *slot = message;
        }
        self.set_phase(PHASE_FAILED);
    }
}

pub struct Snapshot {
    pub phase: u64,
    pub played: u64,
    pub total: u64,
    pub rate: u64,
    pub looping: bool,
    pub message: String,
}

impl Snapshot {
    pub fn is_busy(&self) -> bool {
        self.phase == PHASE_PREPARING || self.phase == PHASE_PLAYING
    }

    pub fn is_playing(&self) -> bool {
        self.phase == PHASE_PLAYING
    }

    pub fn label(&self) -> String {
        match self.phase {
            PHASE_PREPARING => "Reading the file.".to_string(),
            PHASE_PLAYING => {
                let total = self.total.max(1);
                let secs = |frames: u64| {
                    if self.rate == 0 {
                        0
                    } else {
                        frames / self.rate
                    }
                };
                format!(
                    "Playing {:02}:{:02} / {:02}:{:02}",
                    secs(self.played) / 60,
                    secs(self.played) % 60,
                    secs(total) / 60,
                    secs(total) % 60
                )
            }
            PHASE_DONE | PHASE_FAILED | PHASE_IDLE => self.message.clone(),
            _ => String::new(),
        }
    }

    pub fn show_bar(&self) -> bool {
        self.phase == PHASE_PLAYING || self.phase == PHASE_PREPARING
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 {
            0.0
        } else {
            (self.played as f32 / self.total as f32).clamp(0.0, 1.0)
        }
    }
}

pub struct Player {
    share: Arc<Share>,
    thread: Option<JoinHandle<()>>,
}

impl Player {
    pub fn new() -> Self {
        Self {
            share: Share::new(),
            thread: None,
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.share.snapshot()
    }

    pub fn play(&mut self, path: std::path::PathBuf, device_name: String) {
        self.start(false, move |share| play_file(&path, &device_name, &share));
    }

    pub fn listen(&mut self, pcm: Vec<f32>, rate: u32, device_name: String) {
        self.start(false, move |share| {
            play_pcm(
                pcm,
                rate,
                &device_name,
                &share,
                "Finished listening.",
                false,
            )
        });
    }

    pub fn listen_loop(&mut self, pcm: Vec<f32>, rate: u32, device_name: String) {
        self.start(true, move |share| {
            play_pcm(pcm, rate, &device_name, &share, "Finished listening.", true)
        });
    }

    fn start(
        &mut self,
        looping: bool,
        work: impl FnOnce(Arc<Share>) -> Result<(), String> + Send + 'static,
    ) {
        self.stop();
        let share = Arc::clone(&self.share);
        share.stop.store(false, Ordering::Relaxed);
        share.looping.store(looping, Ordering::Relaxed);
        share.played.store(0, Ordering::Relaxed);
        share.total.store(0, Ordering::Relaxed);
        share.set_phase(PHASE_PREPARING);
        if let Ok(mut message) = share.message.lock() {
            message.clear();
        }
        self.thread = Some(thread::spawn(move || {
            if let Err(err) = work(Arc::clone(&share)) {
                if share.stop.load(Ordering::Relaxed) {
                    share.set_phase(PHASE_IDLE);
                    if let Ok(mut message) = share.message.lock() {
                        *message = "Stopped.".into();
                    }
                } else {
                    share.fail(err);
                }
            }
        }));
    }

    pub fn stop(&mut self) {
        self.share.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if self.share.phase.load(Ordering::Relaxed) == PHASE_PLAYING
            || self.share.phase.load(Ordering::Relaxed) == PHASE_PREPARING
        {
            if let Ok(mut message) = self.share.message.lock() {
                *message = "Stopped.".into();
            }
            self.share.set_phase(PHASE_IDLE);
        }
    }
}

impl Drop for Player {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Length of an audio file in seconds, from the container. Does not decode the samples.
pub fn media_seconds(path: &Path) -> Result<f64, String> {
    let file = File::open(path)
        .map_err(|err| format!("Could not open {}: {err}", path.display()))?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let hint = hint_from_path(path);
    let format = symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    let track = format
        .default_track(TrackType::Audio)
        .ok_or_else(|| "That file has no audio track.".to_string())?;
    if let (Some(time_base), Some(duration)) = (track.time_base, track.duration) {
        if let Some(time) = time_base.calc_duration(duration) {
            return Ok(time.as_secs_f64());
        }
    }
    let rate = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .and_then(|audio| audio.sample_rate)
        .unwrap_or(0);
    if let (Some(frames), true) = (track.num_frames, rate > 0) {
        return Ok(frames as f64 / f64::from(rate));
    }
    Err(format!("Could not read the length of {}.", path.display()))
}

pub fn output_device_names() -> Result<Vec<String>, String> {
    let host = cpal::default_host();
    let devices = host
        .output_devices()
        .map_err(|err| format!("Could not list output devices: {err}"))?;
    let mut names = Vec::new();
    for device in devices {
        if let Some(name) = output_name(&device) {
            names.push(name);
        }
    }
    names.sort();
    names.dedup();
    Ok(names)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum OutputKind {
    Jack,
    Speakers,
    Display,
    Wireless,
    Other,
}

pub(crate) fn output_kind(name: &str) -> OutputKind {
    let name = name.to_lowercase();
    if is_display(&name) {
        OutputKind::Display
    } else if is_wireless(&name) {
        OutputKind::Wireless
    } else if is_jack(&name) {
        OutputKind::Jack
    } else if is_speaker(&name) {
        OutputKind::Speakers
    } else {
        OutputKind::Other
    }
}

pub(crate) fn choose_preview(saved: Option<&str>, names: &[String]) -> Option<String> {
    if let Some(saved) = kept(saved, names) {
        return Some(saved);
    }
    [
        OutputKind::Speakers,
        OutputKind::Jack,
        OutputKind::Other,
        OutputKind::Wireless,
        OutputKind::Display,
    ]
    .into_iter()
    .find_map(|kind| first_kind(names, kind))
}

pub(crate) fn choose_transfer(
    saved: Option<&str>,
    names: &[String],
    preview: Option<&str>,
) -> Option<String> {
    if let Some(saved) = kept(saved, names) {
        return Some(saved);
    }
    first_kind(names, OutputKind::Jack)
        .or_else(|| kept(preview, names))
        .or_else(|| choose_preview(None, names))
}

#[cfg(test)]
pub(crate) fn pack_output_line(selected: Option<&str>) -> String {
    match selected {
        Some(selected) => format!("The pack plays through {selected}."),
        None => "No pack output is listed.".into(),
    }
}

fn kept(saved: Option<&str>, names: &[String]) -> Option<String> {
    saved.and_then(|saved| names.iter().find(|name| name == &saved).cloned())
}

fn first_kind(names: &[String], kind: OutputKind) -> Option<String> {
    names.iter().find(|name| output_kind(name) == kind).cloned()
}

fn is_display(name: &str) -> bool {
    name.contains("hdmi")
        || name.contains("displayport")
        || name.contains("digital audio")
        || name.contains("saída digital")
        || name.contains("saida digital")
        || numbered_dash(name)
}

fn numbered_dash(name: &str) -> bool {
    let rest = name.trim_start_matches(|c: char| c.is_ascii_digit());
    rest != name && rest.trim_start().starts_with('-')
}

fn is_wireless(name: &str) -> bool {
    name.contains("bluetooth") || name.contains("hands-free") || name.contains("hands free")
}

fn is_jack(name: &str) -> bool {
    [
        "headphone",
        "headset",
        "auscultador",
        "line out",
        "line-out",
        "line level",
        "ficha",
        "aux",
    ]
    .iter()
    .any(|needle| name.contains(needle))
}

fn is_speaker(name: &str) -> bool {
    name.contains("speaker") || name.contains("altifalante")
}

fn output_name(device: &cpal::Device) -> Option<String> {
    device
        .description()
        .ok()
        .map(|desc| desc.name().to_string())
}

fn play_file(path: &Path, device_name: &str, share: &Share) -> Result<(), String> {
    let (pcm, file_rate) = decode_stereo_until(path, &share.stop)?;
    play_pcm(
        pcm,
        file_rate,
        device_name,
        share,
        "Finished. A full backup should show End on the PO-33.",
        false,
    )
}

fn play_pcm(
    mut pcm: Vec<f32>,
    file_rate: u32,
    device_name: &str,
    share: &Share,
    done: &str,
    looping: bool,
) -> Result<(), String> {
    if share.stop.load(Ordering::Relaxed) {
        return Err("Stopped.".into());
    }
    if pcm.is_empty() {
        return Err("That file has no audio.".into());
    }
    let host = cpal::default_host();
    let device = host
        .output_devices()
        .map_err(|err| format!("Could not list output devices: {err}"))?
        .find(|device| output_name(device).as_deref() == Some(device_name))
        .ok_or_else(|| format!("Output device \"{device_name}\" is not available."))?;

    let (config, sample_format) = stereo_config(&device, file_rate)?;
    let device_rate = config.sample_rate;
    if device_rate != file_rate {
        pcm = resample_interleaved(&pcm, 2, file_rate, device_rate)?;
    }
    if share.stop.load(Ordering::Relaxed) {
        return Err("Stopped.".into());
    }
    let frames = (pcm.len() / 2) as u64;
    share.total.store(frames, Ordering::Relaxed);
    share.rate.store(device_rate as u64, Ordering::Relaxed);
    share.set_phase(PHASE_PLAYING);

    let cursor = Arc::new(AtomicU64::new(0));
    let stop = Arc::clone(&share.stop);
    let played = &share.played;
    let channels = config.channels as usize;
    let err_flag = Arc::new(Mutex::new(None::<String>));

    let stream = match sample_format {
        SampleFormat::F32 => build_stream::<f32>(
            &device,
            config,
            Arc::clone(&cursor),
            pcm,
            channels,
            Arc::clone(&stop),
            Arc::clone(&err_flag),
            looping,
        )?,
        SampleFormat::I16 => build_stream::<i16>(
            &device,
            config,
            Arc::clone(&cursor),
            pcm,
            channels,
            Arc::clone(&stop),
            Arc::clone(&err_flag),
            looping,
        )?,
        SampleFormat::U16 => build_stream::<u16>(
            &device,
            config,
            Arc::clone(&cursor),
            pcm,
            channels,
            Arc::clone(&stop),
            Arc::clone(&err_flag),
            looping,
        )?,
        other => {
            return Err(format!(
                "This output uses {other:?}, which the loader does not play."
            ));
        }
    };
    stream
        .play()
        .map_err(|err| format!("Could not start playback: {err}"))?;

    while !stop.load(Ordering::Relaxed) {
        let mut at = cursor.load(Ordering::Relaxed) / 2;
        if looping && frames > 0 {
            at %= frames;
        }
        played.store(at, Ordering::Relaxed);
        if !looping && at >= frames {
            break;
        }
        if let Ok(slot) = err_flag.lock() {
            if let Some(err) = slot.clone() {
                return Err(err);
            }
        }
        thread::sleep(Duration::from_millis(40));
    }
    if !stop.load(Ordering::Relaxed) {
        let drain_until = std::time::Instant::now() + Duration::from_millis(300);
        while !stop.load(Ordering::Relaxed) && std::time::Instant::now() < drain_until {
            thread::sleep(Duration::from_millis(20));
        }
    }
    drop(stream);
    if stop.load(Ordering::Relaxed) {
        share.set_phase(PHASE_IDLE);
        if let Ok(mut message) = share.message.lock() {
            *message = "Stopped.".into();
        }
    } else {
        played.store(frames, Ordering::Relaxed);
        if let Ok(mut message) = share.message.lock() {
            *message = done.to_string();
        }
        share.set_phase(PHASE_DONE);
    }
    Ok(())
}

fn build_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    cursor: Arc<AtomicU64>,
    pcm: Vec<f32>,
    device_channels: usize,
    stop: Arc<AtomicBool>,
    err_flag: Arc<Mutex<Option<String>>>,
    looping: bool,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + FromSample<f32>,
{
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                let mut index = cursor.load(Ordering::Relaxed) as usize;
                let end = pcm.len() & !1;
                for frame in data.chunks_mut(device_channels.max(1)) {
                    let stopped = stop.load(Ordering::Relaxed);
                    if looping && end >= 2 && index + 1 >= end {
                        index = 0;
                    }
                    let ended = stopped || index + 1 >= end;
                    let (left, right) = if ended {
                        (0.0, 0.0)
                    } else {
                        let pair = (pcm[index], pcm[index + 1]);
                        index += 2;
                        pair
                    };
                    write_frame(frame, left, right);
                }
                cursor.store(index as u64, Ordering::Relaxed);
            },
            move |err| {
                if let Ok(mut slot) = err_flag.lock() {
                    *slot = Some(format!("Playback stopped: {err}"));
                }
            },
            None,
        )
        .map_err(|err| format!("Could not open the output: {err}"))
}

fn write_frame<T>(frame: &mut [T], left: f32, right: f32)
where
    T: Sample + FromSample<f32>,
{
    match frame {
        [] => {}
        [only] => *only = Sample::from_sample(left),
        [l, r, rest @ ..] => {
            *l = Sample::from_sample(left);
            *r = Sample::from_sample(right);
            for sample in rest {
                *sample = Sample::from_sample(0.0);
            }
        }
    }
}

fn stereo_config(
    device: &cpal::Device,
    file_rate: u32,
) -> Result<(StreamConfig, SampleFormat), String> {
    let ranges = device
        .supported_output_configs()
        .map_err(|err| format!("Could not read output formats: {err}"))?;
    let mut fallback = None;
    for range in ranges {
        if range.channels() < 2 {
            continue;
        }
        let format = range.sample_format();
        if matches!(
            format,
            SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
        ) && range.min_sample_rate() <= file_rate
            && range.max_sample_rate() >= file_rate
        {
            let picked = range.with_sample_rate(file_rate);
            return Ok((picked.config(), picked.sample_format()));
        }
        if fallback.is_none()
            && matches!(
                format,
                SampleFormat::F32 | SampleFormat::I16 | SampleFormat::U16
            )
        {
            fallback = Some(range);
        }
    }
    let Some(range) = fallback else {
        return Err(
            "That output has no stereo mode. The PO-33 needs both channels of a stereo cable."
                .into(),
        );
    };
    let picked = range.with_max_sample_rate();
    Ok((picked.config(), picked.sample_format()))
}

#[cfg(test)]
pub fn decode_stereo(path: &Path) -> Result<(Vec<f32>, u32), String> {
    let (pcm, rate, channels) = decode_until(path, &AtomicBool::new(false), true)?;
    if channels != 2 {
        return Err(
            "That file is not stereo. A PO-33 transfer uses the left and right channels.".into(),
        );
    }
    Ok((pcm, rate))
}

pub(crate) fn decode_channels(path: &Path) -> Result<(Vec<f32>, u32, usize), String> {
    decode_until(path, &AtomicBool::new(false), false)
}

fn decode_stereo_until(path: &Path, stop: &AtomicBool) -> Result<(Vec<f32>, u32), String> {
    let (pcm, rate, channels) = decode_until(path, stop, true)?;
    if channels != 2 {
        return Err(
            "That file is not stereo. A PO-33 transfer uses the left and right channels.".into(),
        );
    }
    Ok((pcm, rate))
}

fn decode_until(
    path: &Path,
    stop: &AtomicBool,
    stereo_only: bool,
) -> Result<(Vec<f32>, u32, usize), String> {
    let file =
        File::open(path).map_err(|err| format!("Could not open {}: {err}", path.display()))?;
    let source = MediaSourceStream::new(Box::new(file), Default::default());
    let hint = hint_from_path(path);
    let mut format = symphonia::default::get_probe()
        .probe(
            &hint,
            source,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(|err| format!("Could not read {}: {err}", path.display()))?;
    let track = format
        .default_track(TrackType::Audio)
        .cloned()
        .ok_or_else(|| "That file has no audio track.".to_string())?;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .cloned()
        .ok_or_else(|| "That file has no audio track.".to_string())?;
    let track_id = track.id;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(&params, &AudioDecoderOptions::default())
        .map_err(|err| format!("Could not decode {}: {err}", path.display()))?;

    let mut pcm = Vec::new();
    let mut rate = params.sample_rate.unwrap_or(0);
    let mut channels = params.channels.as_ref().map(|ch| ch.count()).unwrap_or(0);
    let mut saw_audio = false;

    loop {
        if stop.load(Ordering::Relaxed) {
            return Err("Stopped.".into());
        }
        let packet = match format.next_packet() {
            Ok(Some(packet)) => packet,
            Ok(None) => break,
            Err(AudioError::IoError(err)) if err.kind() == std::io::ErrorKind::UnexpectedEof => {
                break;
            }
            Err(AudioError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(_) => break,
        };
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(AudioError::DecodeError(_)) | Err(AudioError::IoError(_)) => continue,
            Err(AudioError::ResetRequired) => {
                decoder.reset();
                continue;
            }
            Err(err) => return Err(format!("Could not decode {}: {err}", path.display())),
        };
        let spec = decoded.spec();
        rate = spec.rate();
        let packet_channels = spec.channels().count();
        if saw_audio && packet_channels != channels {
            return Err("That file changes channel count.".into());
        }
        channels = packet_channels;
        saw_audio = true;
        if let Some(err) = channel_error(stereo_only, channels) {
            return Err(err);
        }
        let frames = decoded.frames();
        let start = pcm.len();
        pcm.resize(start + frames * channels, 0.0);
        decoded.copy_to_slice_interleaved(&mut pcm[start..]);
    }

    if !saw_audio {
        if let Some(err) = channel_error(stereo_only, channels) {
            return Err(err);
        }
    }
    if rate == 0 {
        return Err("That file has no sample rate.".into());
    }
    Ok((pcm, rate, channels))
}

fn channel_error(stereo_only: bool, channels: usize) -> Option<String> {
    if stereo_only && channels != 2 {
        Some("That file is not stereo. A PO-33 transfer uses the left and right channels.".into())
    } else if !stereo_only && channels != 1 && channels != 2 {
        if channels > 2 {
            Some("That file has more than two channels.".into())
        } else {
            Some("That file has no audio.".into())
        }
    } else {
        None
    }
}

fn hint_from_path(path: &Path) -> Hint {
    let mut hint = Hint::new();
    if let Some(ext) = path.extension().and_then(|ext| ext.to_str()) {
        hint.with_extension(ext);
    }
    hint
}

pub fn resample_interleaved(
    pcm: &[f32],
    channels: usize,
    from: u32,
    to: u32,
) -> Result<Vec<f32>, String> {
    if channels != 2 {
        return Err("Resampling keeps a stereo file stereo, and this one is not stereo.".into());
    }
    if from == 0 || to == 0 {
        return Err("Sample rate is missing.".into());
    }
    if from == to || pcm.is_empty() {
        return Ok(pcm.to_vec());
    }
    let frames = pcm.len() / channels;
    let input = InterleavedSlice::new(pcm, channels, frames)
        .map_err(|err| format!("Could not lay out the audio: {err}"))?;
    let input: &dyn Adapter<f32> = &input;
    let mut resampler =
        Fft::<f32>::new(from as usize, to as usize, 1024, channels, FixedSync::Both)
            .map_err(|err| format!("Could not resample from {from} Hz to {to} Hz: {err}"))?;
    let output = resampler
        .process_all(input, frames, None)
        .map_err(|err| format!("Could not resample the file: {err}"))?;
    Ok(output.take_data())
}

const MIX_VOICES: usize = 8;

struct Voice {
    id: u64,
    pcm: Vec<f32>,
    pos: usize,
    damp_left: u32,
    damp_len: u32,
    released_at: Option<u64>,
    age: u64,
}

struct MixState {
    voices: Vec<Voice>,
    audition: Option<(Vec<f32>, usize)>,
    tick: u64,
}

impl MixState {
    fn new() -> Self {
        Self {
            voices: Vec::new(),
            audition: None,
            tick: 0,
        }
    }

    fn note_on(&mut self, id: u64, pcm: Vec<f32>, damp_frames: u32) {
        self.voices.retain(|voice| voice.id != id);
        if self.voices.len() >= MIX_VOICES {
            let steal = self
                .voices
                .iter()
                .enumerate()
                .min_by_key(|(_, voice)| (voice.released_at.unwrap_or(u64::MAX), voice.age))
                .map(|(index, _)| index);
            if let Some(index) = steal {
                self.voices.remove(index);
            }
        }
        self.tick += 1;
        self.voices.push(Voice {
            id,
            pcm,
            pos: 0,
            damp_left: 0,
            damp_len: damp_frames.max(1),
            released_at: None,
            age: self.tick,
        });
    }

    fn note_off(&mut self, id: u64) {
        self.tick += 1;
        let at = self.tick;
        for voice in &mut self.voices {
            if voice.id == id && voice.released_at.is_none() {
                voice.released_at = Some(at);
                voice.damp_left = voice.damp_len;
            }
        }
    }

    fn audition(&mut self, pcm: Vec<f32>) {
        self.audition = Some((pcm, 0));
    }

    fn stop(&mut self) {
        self.voices.clear();
        self.audition = None;
    }

    /// One stereo frame. A released voice fades across its damper. It is not cut.
    fn next_frame(&mut self) -> (f32, f32) {
        let mut left = 0.0;
        let mut right = 0.0;
        let mut index = 0;
        while index < self.voices.len() {
            let ended = {
                let voice = &mut self.voices[index];
                voice.pos + 1 >= voice.pcm.len()
                    || (voice.released_at.is_some() && voice.damp_left == 0)
            };
            if ended {
                self.voices.remove(index);
                continue;
            }
            let gain = if self.voices[index].released_at.is_some() {
                let gain = self.voices[index].damp_left as f32 / self.voices[index].damp_len as f32;
                self.voices[index].damp_left -= 1;
                gain
            } else {
                1.0
            };
            let pos = self.voices[index].pos;
            left += self.voices[index].pcm[pos] * gain;
            right += self.voices[index].pcm[pos + 1] * gain;
            self.voices[index].pos += 2;
            index += 1;
        }
        let audition_done = self
            .audition
            .as_ref()
            .is_some_and(|(pcm, pos)| pos + 1 >= pcm.len());
        if audition_done {
            self.audition = None;
        } else if let Some((pcm, pos)) = &mut self.audition {
            left += pcm[*pos];
            right += pcm[*pos + 1];
            *pos += 2;
        }
        let peak = left.abs().max(right.abs());
        if peak > 0.9 {
            let scale = 0.9 / peak;
            left *= scale;
            right *= scale;
        }
        (left, right)
    }
}

enum MixCmd {
    Note { id: u64, pcm: Vec<f32>, damp_frames: u32 },
    Release { id: u64 },
    Audition(Vec<f32>),
    Stop,
}

pub struct Mixer {
    tx: Option<std::sync::mpsc::Sender<MixCmd>>,
    device: Option<String>,
    rate: u32,
    stream: Option<cpal::Stream>,
}

impl Mixer {
    pub fn new() -> Self {
        Self {
            tx: None,
            device: None,
            rate: 44_100,
            stream: None,
        }
    }

    pub fn note_on(
        &mut self,
        device: &str,
        id: u64,
        pcm: Vec<f32>,
        damp_frames: u32,
    ) -> Result<(), String> {
        if pcm.len() < 2 {
            return Ok(());
        }
        self.ensure(device)?;
        let pcm = self.fit(pcm)?;
        let damp_frames = ((damp_frames as u64 * self.rate as u64) / 44_100).max(1) as u32;
        self.send(MixCmd::Note {
            id,
            pcm,
            damp_frames,
        })
    }

    pub fn note_off(&mut self, id: u64) {
        let _ = self.send(MixCmd::Release { id });
    }

    pub fn audition(&mut self, device: &str, pcm: Vec<f32>) -> Result<(), String> {
        if pcm.len() < 2 {
            return Ok(());
        }
        self.ensure(device)?;
        let pcm = self.fit(pcm)?;
        self.send(MixCmd::Audition(pcm))
    }

    pub fn stop(&mut self) {
        let _ = self.send(MixCmd::Stop);
        self.stream = None;
        self.tx = None;
        self.device = None;
    }

    fn fit(&self, pcm: Vec<f32>) -> Result<Vec<f32>, String> {
        if self.rate == 44_100 {
            Ok(pcm)
        } else {
            resample_interleaved(&pcm, 2, 44_100, self.rate)
        }
    }

    fn send(&self, cmd: MixCmd) -> Result<(), String> {
        let Some(tx) = &self.tx else {
            return Err("Choose an output device first.".into());
        };
        tx.send(cmd)
            .map_err(|_| "The listen output is not open.".to_string())
    }

    fn ensure(&mut self, device_name: &str) -> Result<(), String> {
        if self.tx.is_some() && self.device.as_deref() == Some(device_name) {
            return Ok(());
        }
        self.stream = None;
        self.tx = None;
        let (stream, rate, tx) = open_mixer(device_name)?;
        self.stream = Some(stream);
        self.rate = rate;
        self.tx = Some(tx);
        self.device = Some(device_name.to_string());
        Ok(())
    }
}

fn open_mixer(
    device_name: &str,
) -> Result<(cpal::Stream, u32, std::sync::mpsc::Sender<MixCmd>), String> {
    let host = cpal::default_host();
    let device = host
        .output_devices()
        .map_err(|err| format!("Could not list output devices: {err}"))?
        .find(|device| output_name(device).as_deref() == Some(device_name))
        .ok_or_else(|| format!("Output device \"{device_name}\" is not available."))?;
    let (config, sample_format) = stereo_config(&device, 44_100)?;
    let rate = config.sample_rate;
    let channels = config.channels as usize;
    let (tx, rx) = std::sync::mpsc::channel();
    let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
    let stream = match sample_format {
        SampleFormat::F32 => mix_stream::<f32>(&device, config, channels, rx)?,
        SampleFormat::I16 => mix_stream::<i16>(&device, config, channels, rx)?,
        SampleFormat::U16 => mix_stream::<u16>(&device, config, channels, rx)?,
        other => {
            return Err(format!(
                "This output uses {other:?}, which the loader does not play."
            ));
        }
    };
    stream
        .play()
        .map_err(|err| format!("Could not start playback: {err}"))?;
    Ok((stream, rate, tx))
}

fn mix_stream<T>(
    device: &cpal::Device,
    config: StreamConfig,
    channels: usize,
    rx: std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<MixCmd>>>,
) -> Result<cpal::Stream, String>
where
    T: cpal::SizedSample + FromSample<f32>,
{
    let mut state = MixState::new();
    device
        .build_output_stream(
            config,
            move |data: &mut [T], _| {
                if let Ok(rx) = rx.try_lock() {
                    while let Ok(cmd) = rx.try_recv() {
                        match cmd {
                            MixCmd::Note {
                                id,
                                pcm,
                                damp_frames,
                            } => state.note_on(id, pcm, damp_frames),
                            MixCmd::Release { id } => state.note_off(id),
                            MixCmd::Audition(pcm) => state.audition(pcm),
                            MixCmd::Stop => state.stop(),
                        }
                    }
                }
                for frame in data.chunks_mut(channels.max(1)) {
                    let (left, right) = state.next_frame();
                    write_frame(frame, left, right);
                }
            },
            move |_| {},
            None,
        )
        .map_err(|err| format!("Could not open the output: {err}"))
}

#[cfg(test)]
fn tone(value: f32, frames: usize) -> Vec<f32> {
    vec![value; frames * 2]
}

#[cfg(test)]
mod mix_tests {
    use super::*;

    #[test]
    fn a_second_note_does_not_restart_the_first() {
        let mut mix = MixState::new();
        mix.note_on(1, tone(0.4, 8), 4);
        let (left, _) = mix.next_frame();
        assert!((left - 0.4).abs() < 0.001);
        mix.note_on(2, tone(0.4, 8), 4);
        let (left, _) = mix.next_frame();
        assert!(left > 0.7, "both notes sound, got {left}");
        assert_eq!(mix.voices[0].pos, 4);
    }

    #[test]
    fn releasing_a_key_damps_instead_of_cutting() {
        let mut mix = MixState::new();
        mix.note_on(1, tone(0.5, 8), 4);
        mix.note_off(1);
        let (left, _) = mix.next_frame();
        assert!((left - 0.5).abs() < 0.001, "the first damp frame is still the note, got {left}");
        let (later, _) = mix.next_frame();
        assert!(later < left && later > 0.0, "the damper fades, got {later}");
    }

    #[test]
    fn a_ninth_note_replaces_the_oldest_released_voice() {
        let mut mix = MixState::new();
        for id in 1..=8 {
            mix.note_on(id, tone(0.1, 4), 2);
        }
        mix.note_off(1);
        mix.note_off(2);
        mix.note_on(9, tone(0.1, 4), 2);
        assert!(mix.voices.iter().all(|voice| voice.id != 1));
        assert!(mix.voices.iter().any(|voice| voice.id == 2));
        assert!(mix.voices.iter().any(|voice| voice.id == 9));
        assert_eq!(mix.voices.len(), 8);
    }

    #[test]
    fn an_audition_does_not_drop_a_ringing_note() {
        let mut mix = MixState::new();
        mix.note_on(1, tone(0.4, 4), 2);
        mix.audition(tone(0.2, 4));
        let (left, _) = mix.next_frame();
        assert!(left > 0.5);
        assert_eq!(mix.voices.len(), 1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_rate_is_unchanged() {
        let pcm = vec![0.0, 1.0, -0.5, 0.25];
        let out = resample_interleaved(&pcm, 2, 44100, 44100).unwrap();
        assert_eq!(out, pcm);
    }

    #[test]
    fn rejects_a_mono_buffer() {
        let err = resample_interleaved(&[0.0, 1.0], 1, 44100, 48000).unwrap_err();
        assert!(err.contains("stereo"));
    }

    #[test]
    fn resample_keeps_energy_at_the_tail() {
        let mut pcm = vec![0.0; 4_000];
        pcm[3998] = 0.8;
        pcm[3999] = -0.8;
        let out = resample_interleaved(&pcm, 2, 8_000, 16_000).unwrap();
        assert!(out.len() > pcm.len());
        assert_eq!(out.len() % 2, 0);
        let tail: f32 = out[out.len() - 80..]
            .iter()
            .map(|sample| sample.abs())
            .sum();
        assert!(tail > 0.05, "tail energy {tail}");
    }

    #[test]
    fn decodes_a_stereo_wav() {
        let dir = std::env::temp_dir().join(format!("po33-wav-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone.wav");
        write_pcm16(&path, 8000, &[0, i16::MAX, 0, i16::MIN]);
        let (pcm, rate) = decode_stereo(&path).unwrap();
        assert_eq!(rate, 8000);
        assert_eq!(pcm.len(), 4);
        assert!(pcm[1] > 0.99);
        assert!(pcm[3] < -0.99);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn decodes_24_bit_stereo() {
        let dir = std::env::temp_dir().join(format!("po33-wav24-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("tone24.wav");
        write_pcm24(&path, 44100, &[0, 8_388_607, 0, -8_388_608]);
        let (pcm, rate) = decode_stereo(&path).unwrap();
        assert_eq!(rate, 44100);
        assert_eq!(pcm.len(), 4);
        assert!(pcm[1] > 0.99, "left peak {}", pcm[1]);
        assert!(pcm[3] < -0.99, "right peak {}", pcm[3]);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn rejects_a_mono_file() {
        let dir = std::env::temp_dir().join(format!("po33-mono-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("mono.wav");
        write_wav(&path, 8000, 1, 16, &[0, 1000]);
        let err = decode_stereo(&path).unwrap_err();
        assert!(err.contains("stereo"), "{err}");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn pc_outputs() -> Vec<String> {
        vec![
            "1 - LG ULTRAGEAR (AMD High Definition Audio Device)".into(),
            "Headphone (Realtek(R) Audio)".into(),
            "Speaker (Realtek(R) Audio)".into(),
        ]
    }

    #[test]
    fn headphone_jack_beats_speakers_and_the_monitor() {
        let names = pc_outputs();
        let preview = choose_preview(None, &names);
        assert_eq!(preview.as_deref(), Some("Speaker (Realtek(R) Audio)"));
        assert_eq!(
            choose_transfer(None, &names, preview.as_deref()).as_deref(),
            Some("Headphone (Realtek(R) Audio)")
        );
        assert_eq!(
            pack_output_line(Some("Headphone (Realtek(R) Audio)")),
            "The pack plays through Headphone (Realtek(R) Audio)."
        );
        assert_eq!(
            pack_output_line(Some("1 - LG ULTRAGEAR (AMD High Definition Audio Device)")),
            "The pack plays through 1 - LG ULTRAGEAR (AMD High Definition Audio Device)."
        );
    }

    #[test]
    fn only_speakers_stay_the_pack_output() {
        let names = vec!["Speaker (Realtek(R) Audio)".into()];
        assert_eq!(
            choose_transfer(None, &names, Some("Speaker (Realtek(R) Audio)")).as_deref(),
            Some("Speaker (Realtek(R) Audio)")
        );
    }

    #[test]
    fn a_wireless_headphone_loses_to_the_wired_jack() {
        let names = vec![
            "Auscultadores (Bluetooth Hands-Free)".into(),
            "Headphone (Realtek(R) Audio)".into(),
            "Speaker (Realtek(R) Audio)".into(),
        ];
        assert_eq!(
            choose_transfer(None, &names, Some("Speaker (Realtek(R) Audio)")).as_deref(),
            Some("Headphone (Realtek(R) Audio)")
        );
    }

    #[test]
    fn a_saved_pack_output_is_kept() {
        let names = pc_outputs();
        assert_eq!(
            choose_transfer(
                Some("Speaker (Realtek(R) Audio)"),
                &names,
                Some("Speaker (Realtek(R) Audio)")
            )
            .as_deref(),
            Some("Speaker (Realtek(R) Audio)")
        );
        assert_eq!(
            pack_output_line(Some("Speaker (Realtek(R) Audio)")),
            "The pack plays through Speaker (Realtek(R) Audio)."
        );
        assert_eq!(
            choose_transfer(Some("Missing"), &names, Some("Speaker (Realtek(R) Audio)")).as_deref(),
            Some("Headphone (Realtek(R) Audio)")
        );
    }

    #[test]
    #[ignore = "opens the sound card"]
    fn plays_and_stops_a_short_tone() {
        let names = output_device_names().unwrap();
        let device = names.first().cloned().expect("no output device");
        let dir = std::env::temp_dir().join(format!("po33-play-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("quiet.wav");
        let mut samples = Vec::new();
        for n in 0..8_000 {
            let phase = (n as f32) * 440.0 * std::f32::consts::TAU / 8_000.0;
            let sample = (phase.sin() * 600.0) as i16;
            samples.push(sample);
            samples.push(sample);
        }
        write_pcm16(&path, 8_000, &samples);

        let mut player = Player::new();
        player.play(path, device);
        let start = std::time::Instant::now();
        loop {
            let snap = player.snapshot();
            if snap.phase == super::PHASE_FAILED {
                panic!("{}", snap.message);
            }
            if snap.phase == super::PHASE_PLAYING && snap.played > 0 {
                break;
            }
            if start.elapsed() > std::time::Duration::from_secs(5) {
                panic!("playback did not start: {}", snap.label());
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        player.stop();
        let snap = player.snapshot();
        assert!(!snap.is_busy(), "{}", snap.label());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    fn write_pcm16(path: &Path, rate: u32, samples: &[i16]) {
        let wide: Vec<i32> = samples.iter().map(|sample| *sample as i32).collect();
        write_wav(path, rate, 2, 16, &wide);
    }

    fn write_pcm24(path: &Path, rate: u32, samples: &[i32]) {
        write_wav(path, rate, 2, 24, samples);
    }

    fn write_wav(path: &Path, rate: u32, channels: u16, bits: u16, samples: &[i32]) {
        let width = (bits / 8) as usize;
        let data_bytes = samples.len() * width;
        let block = channels as u32 * width as u32;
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
        bytes.extend_from_slice(&bits.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(data_bytes as u32).to_le_bytes());
        for sample in samples {
            let raw = sample.to_le_bytes();
            bytes.extend_from_slice(&raw[..width]);
        }
        std::fs::write(path, bytes).unwrap();
    }
}
