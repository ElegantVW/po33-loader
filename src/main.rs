#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod kit;
mod play;
mod scan;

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
}

enum View {
    Load,
    Make,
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
            });
            ui.add_space(6.0);

            match self.view {
                View::Load => self.load_view(ui, &snap),
                View::Make => self.make_view(ui, &snap),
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
            .with_inner_size([760.0, 900.0])
            .with_title("PO-33 Loader"),
        ..Default::default()
    };
    eframe::run_native(
        "PO-33 Loader",
        options,
        Box::new(|_cc| Ok(Box::new(LoaderApp::new()))),
    )
}
