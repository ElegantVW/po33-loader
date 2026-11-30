#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod kit;
mod play;
mod scan;
mod tone;

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::kit::Pack;
use crate::play::{Player, Snapshot};
use crate::scan::{SoundFile, list_sounds};

#[derive(Default, Serialize, Deserialize)]
struct Config {
    folder: Option<PathBuf>,
    device: Option<String>,
}

struct LoaderApp {
    config: Config,
    files: Vec<SoundFile>,
    selected: Option<PathBuf>,
    devices: Vec<String>,
    ears_clear: bool,
    folder_error: Option<String>,
    device_error: Option<String>,
    prompt: Prompt,
    player: Player,
    view: View,
    pack: Pack,
    pack_name: String,
    selected_slot: Option<usize>,
    note: Note,
    sound: tone::Tone,
    roll: tone::Roll,
    tempo: f32,
    key_root: u8,
    design_slot: usize,
    gesture: Option<Gesture>,
}

#[derive(Clone, Copy)]
struct Gesture {
    index: usize,
    pitch: u8,
}

enum View {
    Load,
    Make,
    Design,
}

enum Note {
    None,
    Saved(String),
    Problem(String),
}

enum Prompt {
    None,
    Kind,
    Wipe,
    Overwrite(PathBuf),
}

impl LoaderApp {
    fn new() -> Self {
        let config = load_config();
        let mut app = Self {
            files: Vec::new(),
            selected: None,
            devices: Vec::new(),
            ears_clear: false,
            folder_error: None,
            device_error: None,
            prompt: Prompt::None,
            player: Player::new(),
            view: View::Load,
            pack: Pack::new(),
            pack_name: "my-pack".to_string(),
            selected_slot: None,
            note: Note::None,
            sound: tone::Tone::new(),
            roll: tone::Roll::new(),
            tempo: 86.0,
            key_root: 48,
            design_slot: 0,
            gesture: None,
            config,
        };
        app.reload_folder();
        app.reload_devices();
        app
    }

    fn reload_folder(&mut self) {
        self.folder_error = None;
        self.files.clear();
        let Some(folder) = self.config.folder.clone() else {
            self.selected = None;
            return;
        };
        match list_sounds(&folder) {
            Ok(files) => {
                if self
                    .selected
                    .as_ref()
                    .is_some_and(|path| !files.iter().any(|file| &file.path == path))
                {
                    self.selected = None;
                }
                self.files = files;
            }
            Err(err) => {
                self.selected = None;
                self.folder_error = Some(format!("Could not read {}: {err}", folder.display()));
            }
        }
    }

    fn reload_devices(&mut self) {
        match play::output_device_names() {
            Ok(names) => {
                self.device_error = None;
                if self
                    .config
                    .device
                    .as_ref()
                    .is_some_and(|name| !names.iter().any(|have| have == name))
                {
                    self.config.device = None;
                }
                if self.config.device.is_none() {
                    self.config.device = names.first().cloned();
                    save_config(&self.config);
                }
                self.devices = names;
            }
            Err(err) => {
                self.devices.clear();
                self.device_error = Some(err);
            }
        }
    }

    fn choose_folder(&mut self) {
        let mut dialog = rfd::FileDialog::new();
        if let Some(folder) = &self.config.folder {
            dialog = dialog.set_directory(folder);
        }
        if let Some(folder) = dialog.pick_folder() {
            self.config.folder = Some(folder);
            save_config(&self.config);
            self.reload_folder();
        }
    }

    fn start(&mut self) {
        let Some(path) = self.selected.clone() else {
            return;
        };
        let Some(device) = self.config.device.clone() else {
            return;
        };
        self.prompt = Prompt::None;
        self.player.play(path, device);
    }
}

impl eframe::App for LoaderApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let snap = self.player.snapshot();
        if snap.is_busy() {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }

        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("PO-33 Loader");
            ui.label(match self.view {
                View::Load => {
                    "Plays a soundpack out of the computer so a PO-33 can record the transfer."
                }
                View::Make => "Build a pack for all 16 slots. The bar is the unit's 40 seconds.",
                View::Design => "Draw a Rhodes or a synth part. It lands in the same pack.",
            });
            ui.add_space(8.0);

            ui.horizontal(|ui| {
                let folder = self
                    .config
                    .folder
                    .as_ref()
                    .map(|path| path.display().to_string())
                    .unwrap_or_else(|| "No folder chosen".to_string());
                ui.label(folder);
                if ui.button("Choose folder").clicked() {
                    self.choose_folder();
                }
            });
            if let Some(err) = &self.folder_error {
                ui.colored_label(egui::Color32::from_rgb(180, 40, 40), err);
            }

            ui.horizontal(|ui| {
                let selected = self
                    .config
                    .device
                    .clone()
                    .unwrap_or_else(|| "No output device".to_string());
                egui::ComboBox::from_id_salt("output-device")
                    .selected_text(selected)
                    .show_ui(ui, |ui| {
                        for name in &self.devices {
                            if ui
                                .selectable_label(self.config.device.as_deref() == Some(name), name)
                                .clicked()
                            {
                                self.config.device = Some(name.clone());
                                save_config(&self.config);
                            }
                        }
                    });
                if ui.button("Refresh devices").clicked() {
                    self.reload_devices();
                }
            });
            if let Some(err) = &self.device_error {
                ui.colored_label(egui::Color32::from_rgb(180, 40, 40), err);
            }

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui
                    .selectable_label(matches!(self.view, View::Load), "Load")
                    .clicked()
                {
                    self.view = View::Load;
                    self.prompt = Prompt::None;
                }
                if ui
                    .selectable_label(matches!(self.view, View::Make), "Make")
                    .clicked()
                {
                    self.view = View::Make;
                    self.prompt = Prompt::None;
                }
                if ui
                    .selectable_label(matches!(self.view, View::Design), "Design")
                    .clicked()
                {
                    self.view = View::Design;
                    self.prompt = Prompt::None;
                }
            });
            ui.add_space(6.0);

            match self.view {
                View::Load => self.load_view(ui, &snap),
                View::Make => self.make_view(ui, &snap),
                View::Design => self.design_view(ui, &snap),
            }
        });

        self.prompts(ui.ctx(), &snap);
    }
}

impl LoaderApp {
    fn load_view(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.label("Soundpacks");
        egui::ScrollArea::vertical()
            .max_height(220.0)
            .show(ui, |ui| {
                if self.config.folder.is_none() {
                    ui.label(
                        "Choose a folder. The loader lists audio files there and one folder down.",
                    );
                } else if self.files.is_empty() {
                    ui.label("No wav, flac, aiff, ogg, or mp3 files in that folder.");
                }
                for file in &self.files {
                    let on = self.selected.as_ref() == Some(&file.path);
                    if ui.selectable_label(on, &file.label).clicked() {
                        self.selected = Some(file.path.clone());
                    }
                }
            });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            let can_play = self.ears_clear
                && self.selected.is_some()
                && self.config.device.is_some()
                && !snap.is_busy();
            if ui
                .add_enabled(can_play, egui::Button::new("Play"))
                .clicked()
            {
                self.prompt = Prompt::Kind;
            }
            if ui
                .add_enabled(snap.is_busy(), egui::Button::new("Stop"))
                .clicked()
            {
                self.player.stop();
            }
            ui.checkbox(&mut self.ears_clear, "Headphones are unplugged");
        });

        if snap.show_bar() {
            ui.add(egui::ProgressBar::new(snap.fraction()).show_percentage());
        }
        let status = snap.label();
        if !status.is_empty() {
            ui.label(status);
        }

        ui.add_space(10.0);
        ui.separator();
        ui.label("Use a stereo 3.5 mm cable from this computer's line out into the PO-33 line in on the left side.");
        ui.label("Turn the computer volume all the way up. Disconnect Bluetooth headphones. Turn off spatial sound and audio enhancements. Those break the signal.");
        ui.label("Full backup: hold write + sound + record until the screen says rcv, then press Play. End means it landed. Err means try again. This erases the samples and patterns on the unit.");
        ui.label("One melodic slot: hold record and a key from 1 to 8, then press Play. That stores the whole sound in that slot.");
        ui.label("One drum slot: hold record and one drum pad (9–16), then press Play. That fills one slot and leaves the rest of the unit alone.");
    }

    fn make_view(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.label("Slots 1–8 are melodic, one sound each. Slots 9–16 are drum kits. Empty slots use no time.");
        ui.label("PO-33 memory");
        ui.add(egui::ProgressBar::new(self.pack.fraction()).text(self.pack.memory_label()));
        match &self.note {
            Note::None => {}
            Note::Saved(text) => {
                ui.label(text);
            }
            Note::Problem(text) => {
                ui.colored_label(egui::Color32::from_rgb(180, 40, 40), text);
            }
        }

        let selected = self.selected_slot;
        egui::ScrollArea::vertical()
            .max_height(420.0)
            .show(ui, |ui| {
                ui.label("Melodic");
                for index in 0..kit::MELODIC_SLOTS {
                    let (line, filled) = match self.pack.melodic(index) {
                        Some(clip) => (
                            format!("{:<2}  {}   {:.2} s", index + 1, clip.name, clip.seconds()),
                            true,
                        ),
                        None => (format!("{:<2}  empty", index + 1), false),
                    };
                    ui.horizontal(|ui| {
                        if ui.selectable_label(selected == Some(index), line).clicked() {
                            self.selected_slot = Some(index);
                        }
                        if ui.button(format!("Add {}", index + 1)).clicked() {
                            self.selected_slot = Some(index);
                            self.add_melodic(index);
                        }
                        if ui
                            .add_enabled(filled, egui::Button::new(format!("Clear {}", index + 1)))
                            .clicked()
                        {
                            self.pack.clear_melodic(index);
                            self.note = Note::None;
                        }
                    });
                }

                ui.add_space(6.0);
                ui.label("Drum");
                for drum in 0..kit::DRUM_SLOTS {
                    let slot = kit::MELODIC_SLOTS + drum;
                    let (line, filled) = {
                        let kit = self.pack.drum(drum).expect("drum slot");
                        if kit.is_empty() {
                            (format!("{:<2}  empty", slot + 1), false)
                        } else {
                            (
                                format!(
                                    "{:<2}  {} hits   {:.2} s",
                                    slot + 1,
                                    kit.hit_count(),
                                    kit.frames() as f64 / kit::RATE as f64
                                ),
                                true,
                            )
                        }
                    };
                    ui.horizontal(|ui| {
                        if ui.selectable_label(selected == Some(slot), line).clicked() {
                            self.selected_slot = Some(slot);
                        }
                        if ui.button(format!("Hits {}", slot + 1)).clicked() {
                            self.selected_slot = Some(slot);
                        }
                        if ui
                            .add_enabled(filled, egui::Button::new(format!("Clear {}", slot + 1)))
                            .clicked()
                        {
                            self.pack.clear_drum(drum);
                            self.note = Note::None;
                        }
                    });
                }

                if let Some(slot) = self.selected_slot.filter(|slot| *slot >= kit::MELODIC_SLOTS) {
                    let drum = slot - kit::MELODIC_SLOTS;
                    ui.add_space(6.0);
                    ui.label(format!(
                        "Hits in slot {slot}. The first filled hit is slice 1. Hold record and key {key} to store it.",
                        slot = slot + 1,
                        key = slot + 1
                    ));
                    for hit in 0..kit::PADS {
                        let (line, filled) = match self.pack.drum(drum).and_then(|kit| kit.get(hit))
                        {
                            Some(clip) => (
                                format!("{:<2}  {}   {:.2} s", hit + 1, clip.name, clip.seconds()),
                                true,
                            ),
                            None => (format!("{:<2}  empty", hit + 1), false),
                        };
                        ui.horizontal(|ui| {
                            ui.label(line);
                            if ui.button(format!("Add {}-{}", slot + 1, hit + 1)).clicked() {
                                self.add_hit(drum, hit);
                            }
                            if ui
                                .add_enabled(
                                    filled,
                                    egui::Button::new(format!("Clear {}-{}", slot + 1, hit + 1)),
                                )
                                .clicked()
                            {
                                self.pack.clear_hit(drum, hit);
                                self.note = Note::None;
                            }
                        });
                    }
                }
            });

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Pack name");
            ui.text_edit_singleline(&mut self.pack_name);
            if ui.button("Save pack").clicked() {
                self.save_pack();
            }
        });
        ui.horizontal(|ui| {
            let can_listen = self
                .selected_slot
                .is_some_and(|slot| self.slot_has_audio(slot))
                && self.config.device.is_some()
                && !snap.is_busy();
            if ui
                .add_enabled(can_listen, egui::Button::new("Listen"))
                .clicked()
            {
                self.listen_slot();
            }
            if ui
                .add_enabled(snap.is_busy(), egui::Button::new("Stop"))
                .clicked()
            {
                self.player.stop();
            }
        });
        if snap.show_bar() {
            ui.add(egui::ProgressBar::new(snap.fraction()).show_percentage());
        }
        let status = snap.label();
        if !status.is_empty() {
            ui.label(status);
        }

        ui.add_space(10.0);
        ui.separator();
        ui.label("40 seconds is the whole PO-33. A full bar fills an empty unit. Sounds already stored leave less room.");
        ui.label("Save writes one file per filled slot. Hold record and that same key, then play the file from Load. A melodic file goes in 1–8. A drum file goes in 9–16.");
        ui.label(
            "This is not a backup. It does not wipe the unit, and it does not store patterns.",
        );
        ui.label("The PO-33 slices a drum slot on transients. A quiet hit can be missed, and a long decay can stick to the next hit. Hold FX until the screen says tri, then trim that slice.");
    }

    fn slot_has_audio(&self, slot: usize) -> bool {
        if slot < kit::MELODIC_SLOTS {
            self.pack.melodic(slot).is_some()
        } else {
            self.pack
                .drum(slot - kit::MELODIC_SLOTS)
                .is_some_and(|kit| !kit.is_empty())
        }
    }

    fn pick_audio(&self) -> Option<PathBuf> {
        let mut dialog = rfd::FileDialog::new().set_title("Add a sound").add_filter(
            "Audio",
            &["wav", "wave", "flac", "aiff", "aif", "ogg", "mp3"],
        );
        if let Some(folder) = &self.config.folder {
            dialog = dialog.set_directory(folder);
        }
        dialog.pick_file()
    }

    fn add_melodic(&mut self, index: usize) {
        let Some(path) = self.pick_audio() else {
            return;
        };
        match kit::load_clip(&path) {
            Ok(clip) => match self.pack.try_place_melodic(index, clip) {
                Ok(()) => self.note = Note::None,
                Err(err) => self.note = Note::Problem(err.message()),
            },
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn add_hit(&mut self, drum: usize, hit: usize) {
        let Some(path) = self.pick_audio() else {
            return;
        };
        match kit::load_clip(&path) {
            Ok(clip) => match self.pack.try_place_hit(drum, hit, clip) {
                Ok(()) => self.note = Note::None,
                Err(err) => self.note = Note::Problem(err.message()),
            },
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn listen_slot(&mut self) {
        let Some(slot) = self.selected_slot else {
            self.note = Note::Problem("Choose a slot first.".into());
            return;
        };
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        match self.pack.slot_pcm(slot) {
            Ok(Some(pcm)) => self.player.listen(pcm, kit::RATE, device),
            Ok(None) => self.note = Note::Problem("That slot is empty.".into()),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn save_pack(&mut self) {
        if self.pack.is_empty() {
            self.note = Note::Problem("Add a sound first.".into());
            return;
        }
        let Some(folder) = self.config.folder.clone() else {
            self.note = Note::Problem("Choose a folder first.".into());
            return;
        };
        let file_name = match kit::pack_dir_name(&self.pack_name) {
            Ok(name) => name,
            Err(err) => {
                self.note = Note::Problem(err);
                return;
            }
        };
        let path = folder.join(file_name);
        if path.exists() {
            self.prompt = Prompt::Overwrite(path);
            return;
        }
        self.write_pack(&path);
    }

    fn write_pack(&mut self, path: &Path) {
        match kit::write_pack(path, &self.pack) {
            Ok(()) => {
                let shown = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("pack");
                self.note = Note::Saved(format!("Saved {shown}."));
                self.reload_folder();
                if let Some(file) = self.files.iter().find(|file| file.path.starts_with(path)) {
                    self.selected = Some(file.path.clone());
                }
            }
            Err(err) => self.note = Note::Problem(err),
        }
    }
}

impl LoaderApp {
    fn design_view(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        self.play_computer_keys(ui);
        egui::ScrollArea::vertical()
            .id_salt("design-page")
            .scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL)
            .show(ui, |ui| {
                ui.label("PO-33 memory");
                ui.add(egui::ProgressBar::new(self.pack.fraction()).text(self.pack.memory_label()));
                match &self.note {
                    Note::None => {}
                    Note::Saved(text) | Note::Problem(text) => {
                        let color = match &self.note {
                            Note::Problem(_) => egui::Color32::from_rgb(180, 40, 40),
                            _ => ui.visuals().text_color(),
                        };
                        ui.colored_label(color, text);
                    }
                }

                ui.horizontal_wrapped(|ui| {
                    for preset in tone::Preset::ALL {
                        if ui
                            .selectable_label(self.sound.preset == preset, preset.label())
                            .clicked()
                        {
                            self.sound.preset = preset;
                            self.sound.apply_preset();
                        }
                    }
                });

                ui.spacing_mut().slider_width = 160.0;
                if self.sound.preset.is_rhodes() {
                    let knobs = &mut self.sound.rhodes;
                    ui.add(egui::Slider::new(&mut knobs.tone, 0.0..=1.0).text("Tone"));
                    ui.add(egui::Slider::new(&mut knobs.click, 0.0..=1.0).text("Click"));
                    ui.add(egui::Slider::new(&mut knobs.tremolo, 0.0..=1.0).text("Tremolo"));
                    ui.add(egui::Slider::new(&mut knobs.tremolo_rate, 2.0..=8.0).text("Tremolo rate"));
                    ui.add(egui::Slider::new(&mut knobs.chorus, 0.0..=1.0).text("Chorus"));
                    ui.add(egui::Slider::new(&mut knobs.tape, 0.0..=1.0).text("Tape"));
                    ui.add(egui::Slider::new(&mut knobs.decay, 0.15..=4.0).text("Decay"));
                } else {
                    ui.horizontal_wrapped(|ui| {
                        ui.label("Wave A");
                        wave_box(ui, "wave-a", &mut self.sound.synth.wave_a);
                        ui.label("Wave B");
                        wave_box(ui, "wave-b", &mut self.sound.synth.wave_b);
                        ui.label("B octave");
                        for octave in [-1, 0, 1] {
                            if ui
                                .selectable_label(
                                    self.sound.synth.octave_b == octave,
                                    octave.to_string(),
                                )
                                .clicked()
                            {
                                self.sound.synth.octave_b = octave;
                            }
                        }
                    });
                    let knobs = &mut self.sound.synth;
                    ui.add(egui::Slider::new(&mut knobs.detune, -40.0..=40.0).text("Detune"));
                    ui.add(egui::Slider::new(&mut knobs.b_mix, 0.0..=1.0).text("B"));
                    ui.add(egui::Slider::new(&mut knobs.noise, 0.0..=1.0).text("Noise"));
                    ui.add(
                        egui::Slider::new(&mut knobs.cutoff, 40.0..=12_000.0)
                            .logarithmic(true)
                            .text("Cutoff"),
                    );
                    ui.add(egui::Slider::new(&mut knobs.resonance, 0.0..=1.0).text("Resonance"));
                    ui.add(egui::Slider::new(&mut knobs.filter_env, 0.0..=4.0).text("Filter envelope"));
                    ui.add(egui::Slider::new(&mut knobs.attack, 0.001..=1.5).text("Attack"));
                    ui.add(egui::Slider::new(&mut knobs.decay, 0.05..=2.0).text("Decay"));
                    ui.add(egui::Slider::new(&mut knobs.sustain, 0.0..=1.0).text("Sustain"));
                    ui.add(egui::Slider::new(&mut knobs.chorus, 0.0..=1.0).text("Chorus"));
                    ui.add(egui::Slider::new(&mut knobs.tape, 0.0..=1.0).text("Tape"));
                }
                ui.add(
                    egui::Slider::new(&mut self.tempo, 70.0..=140.0)
                        .integer()
                        .text("Tempo"),
                );

                ui.horizontal_wrapped(|ui| {
                    if ui.button("Minor 7").clicked() {
                        self.stamp_chord(false);
                    }
                    if ui.button("Minor 9").clicked() {
                        self.stamp_chord(true);
                    }
                    if ui.button("Clear").clicked() {
                        self.roll.clear();
                        self.gesture = None;
                        self.note = Note::None;
                    }
                });
                ui.label("Draw on the grid. Drag right to lengthen a note. Eight notes can sound at once.");
                self.paint_roll(ui);

                ui.horizontal_wrapped(|ui| {
                    ui.label(format!("Keys from {}", note_name(self.key_root)));
                    if ui.button("Lower").clicked() {
                        self.shift_octave(-1);
                    }
                    if ui.button("Higher").clicked() {
                        self.shift_octave(1);
                    }
                    for semis in 0..13 {
                        let pitch = self.key_root + semis;
                        if ui.button(note_name(pitch)).clicked() {
                            self.preview_pitch(pitch);
                        }
                    }
                });

                ui.horizontal_wrapped(|ui| {
                    ui.label("Slot");
                    for slot in 0..16 {
                        if ui
                            .selectable_label(self.design_slot == slot, format!("Slot {}", slot + 1))
                            .clicked()
                        {
                            self.design_slot = slot;
                        }
                    }
                });
                ui.horizontal(|ui| {
                    if ui.button("Use in slot").clicked() {
                        self.use_in_slot();
                    }
                    if ui
                        .add_enabled(!snap.is_busy(), egui::Button::new("Listen"))
                        .clicked()
                    {
                        self.listen_roll();
                    }
                    if ui
                        .add_enabled(snap.is_busy(), egui::Button::new("Stop"))
                        .clicked()
                    {
                        self.player.stop();
                    }
                });
                if snap.show_bar() {
                    ui.add(egui::ProgressBar::new(snap.fraction()).show_percentage());
                }
                let status = snap.label();
                if !status.is_empty() {
                    ui.label(status);
                }

                ui.add_space(8.0);
                ui.separator();
                ui.label("Key 5 on the PO-33 plays this pitch. A drawn chord or riff stays that shape on every key.");
                ui.label("Use in slot adds the roll to the pack. The bar is the whole unit. A drum slot takes the first empty hit.");
                ui.label("The keys preview the tone. Z and X move the octave. Listen is not a transfer.");
            });
    }

    fn play_computer_keys(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        const KEYS: [(egui::Key, u8); 13] = [
            (egui::Key::A, 0),
            (egui::Key::W, 1),
            (egui::Key::S, 2),
            (egui::Key::E, 3),
            (egui::Key::D, 4),
            (egui::Key::F, 5),
            (egui::Key::T, 6),
            (egui::Key::G, 7),
            (egui::Key::Y, 8),
            (egui::Key::H, 9),
            (egui::Key::U, 10),
            (egui::Key::J, 11),
            (egui::Key::K, 12),
        ];
        for (key, semis) in KEYS {
            if ui.input(|input| input.key_pressed(key)) {
                self.preview_pitch(self.key_root + semis);
            }
        }
        if ui.input(|input| input.key_pressed(egui::Key::Z)) {
            self.shift_octave(-1);
        }
        if ui.input(|input| input.key_pressed(egui::Key::X)) {
            self.shift_octave(1);
        }
    }

    fn shift_octave(&mut self, direction: i32) {
        let next = self.key_root as i32 + direction * 12;
        if (36..=60).contains(&next) {
            self.key_root = next as u8;
        }
    }

    fn stamp_chord(&mut self, ninth: bool) {
        let result = if ninth {
            self.roll.stamp_minor9(self.key_root)
        } else {
            self.roll.stamp_minor7(self.key_root)
        };
        self.gesture = None;
        self.note = match result {
            Ok(()) => Note::None,
            Err(err) => Note::Problem(err.message()),
        };
    }

    fn preview_pitch(&mut self, pitch: u8) {
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        let pcm = tone::preview(&self.sound, pitch);
        self.player.listen(pcm, kit::RATE, device);
    }

    fn listen_roll(&mut self) {
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        match tone::render(&self.sound, &self.roll, self.tempo) {
            Ok(pcm) => self.player.listen(pcm, kit::RATE, device),
            Err(err) => self.note = Note::Problem(err.message()),
        }
    }

    fn use_in_slot(&mut self) {
        match tone::place_roll(
            &mut self.pack,
            self.design_slot,
            &self.sound,
            &self.roll,
            self.tempo,
        ) {
            Ok(()) => self.note = Note::Saved(format!("In slot {}.", self.design_slot + 1)),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn paint_roll(&mut self, ui: &mut egui::Ui) {
        const CELL_W: f32 = 18.0;
        const CELL_H: f32 = 16.0;
        const LABEL_W: f32 = 36.0;
        let rows = u16::from(tone::HIGH - tone::LOW) + 1;
        let size = egui::vec2(
            LABEL_W + f32::from(tone::STEPS) * CELL_W,
            f32::from(rows) * CELL_H,
        );
        egui::ScrollArea::both()
            .id_salt("piano-roll")
            .scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL)
            .max_height(320.0)
            .show(ui, |ui| {
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                self.edit_roll(ui, rect);
                draw_roll(ui, rect, &self.roll);
                // The drag response keeps the pointer claim so the page does not take it.
                let _ = response;
            });
    }

    fn edit_roll(&mut self, ui: &mut egui::Ui, rect: egui::Rect) {
        let pressed = ui.input(|input| input.pointer.primary_pressed());
        let down = ui.input(|input| input.pointer.primary_down());
        let released = ui.input(|input| input.pointer.primary_released());
        let pos = ui.input(|input| input.pointer.interact_pos());
        if let Some(pos) = pos {
            if let Some((pitch, step)) = cell_at(rect, pos) {
                if pressed {
                    if self.roll.covers(pitch, step) {
                        self.roll.remove_covering(pitch, step);
                        self.gesture = None;
                        self.note = Note::None;
                    } else {
                        match self.roll.try_start(pitch, step) {
                            Ok(index) => {
                                self.gesture = Some(Gesture { index, pitch });
                                self.note = Note::None;
                            }
                            Err(err) => {
                                self.gesture = None;
                                self.note = Note::Problem(err.message());
                            }
                        }
                    }
                } else if down {
                    if let Some(gesture) = self.gesture {
                        if pitch == gesture.pitch {
                            if let Err(err) = self.roll.try_extend(gesture.index, step) {
                                self.note = Note::Problem(err.message());
                                self.gesture = None;
                            }
                        }
                    }
                }
            }
        }
        if released {
            self.gesture = None;
        }
    }
}

fn draw_roll(ui: &egui::Ui, rect: egui::Rect, roll: &tone::Roll) {
    const CELL_W: f32 = 18.0;
    const CELL_H: f32 = 16.0;
    const LABEL_W: f32 = 36.0;
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    let rows = u16::from(tone::HIGH - tone::LOW) + 1;
    for row in 0..rows {
        let pitch = tone::HIGH - row as u8;
        let y = rect.top() + f32::from(row) * CELL_H;
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + LABEL_W, y),
            egui::vec2(f32::from(tone::STEPS) * CELL_W, CELL_H),
        );
        if is_black(pitch) {
            painter.rect_filled(row_rect, 0.0, egui::Color32::from_black_alpha(40));
        }
        if pitch % 12 == 0 {
            painter.text(
                egui::pos2(rect.left() + 2.0, y + CELL_H * 0.5),
                egui::Align2::LEFT_CENTER,
                note_name(pitch),
                egui::FontId::proportional(11.0),
                ui.visuals().text_color(),
            );
        }
    }
    for step in 0..tone::STEPS {
        let x = rect.left() + LABEL_W + f32::from(step) * CELL_W;
        let strong = step % 16 == 0;
        let beat = step % 4 == 0;
        if beat {
            let color = if strong {
                egui::Color32::from_white_alpha(70)
            } else {
                egui::Color32::from_white_alpha(28)
            };
            painter.line_segment(
                [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
                egui::Stroke::new(1.0, color),
            );
        }
    }
    let note_color = egui::Color32::from_rgb(214, 168, 92);
    for note in roll.notes() {
        let row = f32::from(tone::HIGH - note.pitch);
        let x = rect.left() + LABEL_W + f32::from(note.start) * CELL_W + 1.0;
        let y = rect.top() + row * CELL_H + 1.0;
        let width = f32::from(note.length) * CELL_W - 2.0;
        painter.rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width.max(2.0), CELL_H - 2.0)),
            2.0,
            note_color,
        );
    }
}

fn cell_at(rect: egui::Rect, pos: egui::Pos2) -> Option<(u8, u8)> {
    const CELL_W: f32 = 18.0;
    const CELL_H: f32 = 16.0;
    const LABEL_W: f32 = 36.0;
    if !rect.contains(pos) {
        return None;
    }
    let x = pos.x - rect.left() - LABEL_W;
    let y = pos.y - rect.top();
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let step = (x / CELL_W) as u8;
    let row = (y / CELL_H) as u8;
    let rows = tone::HIGH - tone::LOW;
    if step >= tone::STEPS || row > rows {
        return None;
    }
    Some((tone::HIGH - row, step))
}

fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

fn note_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let octave = i32::from(pitch / 12) - 1;
    format!("{}{octave}", NAMES[usize::from(pitch % 12)])
}

fn wave_box(ui: &mut egui::Ui, id: &str, wave: &mut tone::Wave) {
    egui::ComboBox::from_id_salt(id)
        .selected_text(wave.label())
        .show_ui(ui, |ui| {
            for choice in tone::Wave::ALL {
                ui.selectable_value(wave, choice, choice.label());
            }
        });
}

impl LoaderApp {
    fn prompts(&mut self, ctx: &egui::Context, snap: &Snapshot) {
        if snap.is_busy() && matches!(self.prompt, Prompt::Kind | Prompt::Wipe) {
            self.prompt = Prompt::None;
        }
        match self.prompt {
            Prompt::None => {}
            Prompt::Kind => {
                let mut open = true;
                egui::Window::new("How should this load?")
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        ui.label(
                            "The file itself does not say which gesture the PO-33 is waiting for.",
                        );
                        if let Some(slot) =
                            self.selected.as_ref().and_then(|path| slot_number(path))
                        {
                            ui.label(format!(
                                "This file is named {slot:02}. Hold record and key {slot}."
                            ));
                        }
                        if ui.button("Full backup").clicked() {
                            self.prompt = Prompt::Wipe;
                        }
                        if ui.button("One melodic slot").clicked() {
                            self.start();
                        }
                        ui.label("Melodic: hold record and a key from 1 to 8.");
                        if ui.button("One drum slot").clicked() {
                            self.start();
                        }
                        ui.label("Drum: hold record and a key from 9 to 16.");
                        if ui.button("Cancel").clicked() {
                            self.prompt = Prompt::None;
                        }
                    });
                if !open {
                    self.prompt = Prompt::None;
                }
            }
            Prompt::Wipe => {
                let mut open = true;
                egui::Window::new("This erases the PO-33")
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        ui.label(
                            "A full backup replaces every sample and pattern already on the unit.",
                        );
                        ui.label(
                            "Hold write + sound + record until the screen says rcv, then load.",
                        );
                        ui.horizontal(|ui| {
                            if ui.button("Load backup").clicked() {
                                self.start();
                            }
                            if ui.button("Cancel").clicked() {
                                self.prompt = Prompt::None;
                            }
                        });
                    });
                if !open {
                    self.prompt = Prompt::None;
                }
            }
            Prompt::Overwrite(ref path) => {
                let mut open = true;
                let mut replace = false;
                let mut cancel = false;
                let destination = path.clone();
                egui::Window::new("Replace this pack?")
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        let shown = destination
                            .file_name()
                            .and_then(|name| name.to_str())
                            .unwrap_or("that file");
                        ui.label(format!("{shown} is already in the folder."));
                        ui.horizontal(|ui| {
                            if ui.button("Replace").clicked() {
                                replace = true;
                            }
                            if ui.button("Cancel").clicked() {
                                cancel = true;
                            }
                        });
                    });
                if replace {
                    self.write_pack(&destination);
                    self.prompt = Prompt::None;
                } else if cancel || !open {
                    self.prompt = Prompt::None;
                }
            }
        }
    }
}

fn slot_number(path: &Path) -> Option<u8> {
    let stem = path.file_stem()?.to_str()?;
    let n: u8 = stem.parse().ok()?;
    (1..=16).contains(&n).then_some(n)
}

fn config_path() -> Option<PathBuf> {
    directories::ProjectDirs::from("pt", "ElegantVW", "po33-loader")
        .map(|dirs| dirs.config_dir().join("config.json"))
}

fn load_config() -> Config {
    let Some(path) = config_path() else {
        return Config::default();
    };
    let Ok(text) = std::fs::read_to_string(path) else {
        return Config::default();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

fn save_config(config: &Config) {
    let Some(path) = config_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    if let Ok(text) = serde_json::to_string_pretty(config) {
        let _ = std::fs::write(path, text);
    }
}

fn main() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 980.0])
            .with_title("PO-33 Loader"),
        ..Default::default()
    };
    eframe::run_native(
        "PO-33 Loader",
        options,
        Box::new(|_cc| Ok(Box::new(LoaderApp::new()))),
    )
}
