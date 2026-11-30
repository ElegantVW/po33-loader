#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod kit;
mod play;
mod scan;

use std::path::{Path, PathBuf};
use std::time::Duration;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::kit::Kit;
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
    kit: Kit,
    kit_name: String,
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
            kit: Kit::new(),
            kit_name: "my-kit".to_string(),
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
                View::Make => {
                    "Build a kit that fits in the PO-33. The bar is the unit's 40 seconds."
                }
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
        ui.label("One drum slot: hold record and one drum pad (9–16), then press Play. That fills one slot and leaves the rest of the unit alone.");
    }

    fn make_view(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.label("Sixteen slices, one drum slot. Empty pads are skipped. The first filled pad is slice 1.");
        egui::ScrollArea::vertical()
            .max_height(280.0)
            .show(ui, |ui| {
                for index in 0..kit::PADS {
                    ui.horizontal(|ui| {
                        let line = match self.kit.get(index) {
                            Some(clip) => {
                                format!("{:<2}  {}   {:.2} s", index + 1, clip.name, clip.seconds())
                            }
                            None => format!("{:<2}  empty", index + 1),
                        };
                        ui.label(line);
                        if ui.button(format!("Add {}", index + 1)).clicked() {
                            self.add_hit(index);
                        }
                        let filled = self.kit.get(index).is_some();
                        if ui
                            .add_enabled(filled, egui::Button::new(format!("Clear {}", index + 1)))
                            .clicked()
                        {
                            self.kit.clear(index);
                            self.note = Note::None;
                        }
                    });
                }
            });

        ui.add_space(8.0);
        ui.label("PO-33 memory");
        ui.add(egui::ProgressBar::new(self.kit.fraction()).text(self.kit.memory_label()));
        match &self.note {
            Note::None => {}
            Note::Saved(text) => {
                ui.label(text);
            }
            Note::Problem(text) => {
                ui.colored_label(egui::Color32::from_rgb(180, 40, 40), text);
            }
        }

        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.label("Kit name");
            ui.text_edit_singleline(&mut self.kit_name);
            if ui.button("Save kit").clicked() {
                self.save_kit();
            }
        });
        ui.horizontal(|ui| {
            let can_listen =
                !self.kit.is_empty() && self.config.device.is_some() && !snap.is_busy();
            if ui
                .add_enabled(can_listen, egui::Button::new("Listen"))
                .clicked()
            {
                self.listen_kit();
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
        ui.label("40 seconds is the whole PO-33. A kit that long fills it. If other sounds are already stored, make a shorter kit or record over them.");
        ui.label("Record it into one drum slot: hold record and a pad from 9 to 16, then play the file from Load. This does not wipe the unit.");
        ui.label("The PO-33 slices on transients. A quiet hit can be missed, and a long decay can stick to the next hit. Hold FX until the screen says tri, then trim that slice on the unit.");
    }

    fn add_hit(&mut self, index: usize) {
        let mut dialog = rfd::FileDialog::new().set_title("Add a hit").add_filter(
            "Audio",
            &["wav", "wave", "flac", "aiff", "aif", "ogg", "mp3"],
        );
        if let Some(folder) = &self.config.folder {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else {
            return;
        };
        match kit::load_clip(&path) {
            Ok(clip) => match self.kit.try_place(index, clip) {
                Ok(()) => self.note = Note::None,
                Err(err) => self.note = Note::Problem(err.message()),
            },
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn listen_kit(&mut self) {
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        match self.kit.assemble() {
            Ok(pcm) => self.player.listen(pcm, kit::RATE, device),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn save_kit(&mut self) {
        if self.kit.is_empty() {
            self.note = Note::Problem("Add a hit first.".into());
            return;
        }
        let Some(folder) = self.config.folder.clone() else {
            self.note = Note::Problem("Choose a folder first.".into());
            return;
        };
        let file_name = match kit::kit_file_name(&self.kit_name) {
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
        self.write_kit(&path);
    }

    fn write_kit(&mut self, path: &Path) {
        let pcm = match self.kit.assemble() {
            Ok(pcm) => pcm,
            Err(err) => {
                self.note = Note::Problem(err);
                return;
            }
        };
        match kit::write_kit_wav(path, &pcm) {
            Ok(()) => {
                let shown = path
                    .file_name()
                    .and_then(|name| name.to_str())
                    .unwrap_or("kit");
                self.note = Note::Saved(format!("Saved {shown}."));
                self.reload_folder();
                if self.files.iter().any(|file| file.path == path) {
                    self.selected = Some(path.to_path_buf());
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
                        ui.horizontal(|ui| {
                            if ui.button("Full backup").clicked() {
                                self.prompt = Prompt::Wipe;
                            }
                            if ui.button("One drum slot").clicked() {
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
                egui::Window::new("Replace this kit?")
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
                    self.write_kit(&destination);
                    self.prompt = Prompt::None;
                } else if cancel || !open {
                    self.prompt = Prompt::None;
                }
            }
        }
    }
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
            .with_inner_size([760.0, 800.0])
            .with_title("PO-33 Loader"),
        ..Default::default()
    };
    eframe::run_native(
        "PO-33 Loader",
        options,
        Box::new(|_cc| Ok(Box::new(LoaderApp::new()))),
    )
}
