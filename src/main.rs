#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod backup;
mod kit;
mod play;
mod scan;
mod tone;

use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use eframe::egui;
use serde::{Deserialize, Serialize};

use crate::kit::Pack;
use crate::play::{Player, Snapshot};
use crate::scan::{list_sounds, SoundFile};

const CELL_H: f32 = 16.0;
const LABEL_W: f32 = 58.0;
const GROUND: egui::Color32 = egui::Color32::from_rgb(0x1a, 0x0a, 0x12);
const PAPER: egui::Color32 = egui::Color32::from_rgb(0xff, 0xeb, 0xf2);
const MARK: egui::Color32 = egui::Color32::from_rgb(0xe8, 0x79, 0xa0);
const LIT: egui::Color32 = egui::Color32::from_rgb(0x3d, 0xd6, 0x8c);
const DIM: egui::Color32 = egui::Color32::from_rgb(0x3a, 0x22, 0x2c);

#[derive(Default, Serialize, Deserialize)]
struct Config {
    folder: Option<PathBuf>,
    device: Option<String>,
    #[serde(default)]
    transfer: Option<String>,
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
    mixer: play::Mixer,
    pack: Pack,
    pack_name: String,
    selected_slot: Option<usize>,
    note: Note,
    clips: [tone::ClipDraft; 16],
    tempo: f32,
    swing: f32,
    tool: Tool,
    grid: u8,
    fold: bool,
    key_root: u8,
    design_slot: usize,
    selection: Vec<usize>,
    history: tone::History,
    gesture: Option<Gesture>,
    before_edit: Option<tone::Roll>,
    row_lock: Option<Vec<u8>>,
    drawing: bool,
    length_cache: Option<(PathBuf, f64)>,
    pad_rects: [egui::Rect; 16],
    chosen_hit: Option<usize>,
    keys_on: bool,
    piano_on: bool,
    latched: Vec<u8>,
    pointer_pitch: Option<u8>,
    sounding: Vec<u8>,
    backup_rx: Option<Receiver<Result<backup::Opened, String>>>,
    browser_keys: bool,
    file_preview: bool,
    follow_file: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Draw,
    Select,
}

#[derive(Clone)]
enum Gesture {
    Draw {
        index: usize,
        pitch: u8,
    },
    Move {
        origin_step: u8,
        origin_pitch: u8,
        base: tone::Roll,
        indices: Vec<usize>,
    },
    Resize {
        index: usize,
        base: tone::Roll,
    },
}

enum Note {
    None,
    Saved(String),
    Problem(String),
}

enum Prompt {
    None,
    Wipe,
    Overwrite(PathBuf),
    ReplaceBackup(PathBuf),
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
            mixer: play::Mixer::new(),
            pack: Pack::new(),
            pack_name: "my-pack".to_string(),
            selected_slot: None,
            note: Note::None,
            clips: std::array::from_fn(|_| tone::ClipDraft::default()),
            tempo: 86.0,
            swing: 0.5,
            tool: Tool::Draw,
            grid: 1,
            fold: false,
            key_root: 48,
            design_slot: 0,
            selection: Vec::new(),
            history: tone::History::new(),
            gesture: None,
            before_edit: None,
            row_lock: None,
            drawing: false,
            length_cache: None,
            pad_rects: [egui::Rect::NOTHING; 16],
            chosen_hit: None,
            keys_on: false,
            piano_on: false,
            latched: Vec::new(),
            pointer_pitch: None,
            sounding: Vec::new(),
            backup_rx: None,
            browser_keys: false,
            file_preview: true,
            follow_file: false,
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
                let preview = play::choose_preview(self.config.device.as_deref(), &names);
                let transfer = play::choose_transfer(
                    self.config.transfer.as_deref(),
                    &names,
                    preview.as_deref(),
                );
                if self.config.device != preview || self.config.transfer != transfer {
                    self.config.device = preview;
                    self.config.transfer = transfer;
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
        if !self.ears_clear {
            return;
        }
        let Some(path) = self.selected.clone() else {
            return;
        };
        let Some(device) = self.config.transfer.clone() else {
            return;
        };
        self.prompt = Prompt::None;
        self.mixer.stop();
        self.player.play(path, device);
    }
}

impl eframe::App for LoaderApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let snap = self.player.snapshot();
        if snap.is_busy() || self.backup_rx.is_some() {
            ui.ctx().request_repaint_after(Duration::from_millis(50));
        }
        self.poll_backup();

        self.design_keys(ui);
        self.play_computer_keys(ui);
        self.browse_keys(ui);

        egui::CentralPanel::default().show(ui, |ui| {
            self.face(ui, &snap);
        });
        self.sync_chord(ui);

        self.prompts(ui.ctx(), &snap);
    }
}

impl LoaderApp {
    fn face(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        self.take_drops(ui);
        self.control_bar(ui, snap);
        if self.piano_on {
            self.piano_row(ui);
        }
        self.note_line(ui);

        let width = ui.available_width();
        let height = ui.available_height();
        let browser = 300.0_f32.min(width * 0.30).max(220.0);
        let main_w = (width - browser - 12.0).max(80.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, height),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(browser, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(browser);
                        ui.set_min_height(height);
                        ui.set_max_height(height);
                        self.file_column(ui, snap);
                    },
                );
                ui.separator();
                ui.allocate_ui_with_layout(
                    egui::vec2(main_w, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_width(main_w);
                        ui.set_min_height(height);
                        self.main_column(ui, snap, main_w, height);
                    },
                );
            },
        );
    }

    /// Pads on top of the right column. Draw opens the roll under them, the way Live opens a clip under the session.
    fn main_column(&mut self, ui: &mut egui::Ui, snap: &Snapshot, width: f32, height: f32) {
        ui.set_max_height(height);
        if !self.drawing {
            self.session(ui, width);
            return;
        }
        let detail_h = (height * 0.48).clamp(220.0, (height - 180.0).max(220.0));
        let session_h = (height - detail_h - 6.0).max(120.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, session_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_max_width(width);
                self.session(ui, width);
            },
        );
        ui.separator();
        ui.allocate_ui_with_layout(
            egui::vec2(width, detail_h),
            egui::Layout::top_down(egui::Align::Min),
            |ui| {
                ui.set_max_width(width);
                ui.set_min_height(detail_h);
                self.design_view(ui, snap, width);
            },
        );
    }

    fn session(&mut self, ui: &mut egui::Ui, width: f32) {
        let drum = self
            .selected_slot
            .is_some_and(|slot| slot >= kit::MELODIC_SLOTS);
        let hit_h = if drum { 40.0 } else { 0.0 };
        let pads_h = (ui.available_height() - hit_h).max(40.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, pads_h),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                ui.set_max_width(width);
                self.pad_grid(ui, width);
            },
        );
        if drum {
            self.hit_row(ui, width);
        }
    }

    fn control_bar(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.horizontal(|ui| {
            ui.spacing_mut().slider_width = 72.0;
            ui.add_sized(
                [150.0, 18.0],
                egui::ProgressBar::new(self.pack.fraction()).text(self.pack.memory_label()),
            );
            ui.add(
                egui::Slider::new(&mut self.tempo, 70.0..=140.0)
                    .integer()
                    .text("Tempo"),
            );
            ui.add(
                egui::Slider::new(&mut self.swing, 0.5..=0.66)
                    .custom_formatter(|value, _| format!("{:.0}%", value * 100.0))
                    .text("Swing"),
            );
            if ui
                .add_enabled(!snap.is_busy(), egui::Button::new("Play"))
                .clicked()
            {
                self.play_song();
            }
            if ui
                .add_enabled(snap.is_busy(), egui::Button::new("Stop"))
                .clicked()
            {
                self.player.stop();
            }
            if ui
                .add_enabled(!snap.is_busy(), egui::Button::new("Listen"))
                .clicked()
            {
                if self.drawing {
                    self.listen_roll();
                } else {
                    self.listen_slot();
                }
            }
            let status = snap.label();
            if !status.is_empty() {
                ui.label(status);
            }
            ui.toggle_value(&mut self.keys_on, "Keys");
            ui.toggle_value(&mut self.piano_on, "Piano");
            let spare = ui.available_width() - 64.0;
            if spare > 0.0 {
                ui.add_space(spare);
            }
            ui.toggle_value(&mut self.drawing, "Draw");
        });
        if snap.show_bar() {
            ui.add(egui::ProgressBar::new(snap.fraction()).show_percentage());
        }
    }

    fn note_line(&self, ui: &mut egui::Ui) {
        match &self.note {
            Note::None => {}
            Note::Saved(text) => {
                ui.label(text);
            }
            Note::Problem(text) => {
                ui.colored_label(egui::Color32::from_rgb(180, 40, 40), text);
            }
        }
    }

    fn take_drops(&mut self, ui: &mut egui::Ui) {
        let dropped: Vec<(PathBuf, Option<egui::Pos2>)> = ui.input(|input| {
            let pos = input.pointer.interact_pos();
            input
                .raw
                .dropped_files
                .iter()
                .map(|file| (file.path().to_path_buf(), pos))
                .collect()
        });
        for (path, pos) in dropped {
            if !is_audio_path(&path) {
                continue;
            }
            let slot = pos.and_then(|pos| self.pad_at(pos));
            if let Some(slot) = slot {
                self.place_on_pad(path, slot);
            } else {
                match self.classify(&path) {
                    Ok(scan::TransferKind::WholeMachine) => {
                        self.selected = Some(path);
                        self.note = Note::None;
                    }
                    Ok(scan::TransferKind::OnePad) => {
                        self.note = Note::Problem("Drop the sound on a pad.".into());
                    }
                    Err(err) => self.note = Note::Problem(err),
                }
            }
        }
    }

    fn pad_at(&self, pos: egui::Pos2) -> Option<usize> {
        self.pad_rects
            .iter()
            .position(|rect| rect.contains(pos))
    }

    fn pad_grid(&mut self, ui: &mut egui::Ui, width: f32) {
        let width = width.min(ui.available_width());
        let height = ui.available_height().max(40.0);
        let label_w = 72.0;
        let gap = 8.0;
        let by_w = ((width - label_w - gap * 3.0) / 4.0).max(32.0);
        let by_h = ((height - gap * 4.0) / 4.0).max(32.0);
        let pad = by_w.min(by_h).min(160.0);
        let grid_w = label_w + pad * 4.0 + gap * 3.0;
        let spare = ((width - grid_w) / 2.0).max(0.0);
        const ROWS: [[usize; 4]; 4] = [
            [12, 13, 14, 15],
            [8, 9, 10, 11],
            [4, 5, 6, 7],
            [0, 1, 2, 3],
        ];
        for (index, row) in ROWS.into_iter().enumerate() {
            ui.horizontal(|ui| {
                if spare > 0.0 {
                    ui.add_space(spare);
                }
                let caption = if index < 2 { "drums" } else { "melodic" };
                ui.allocate_ui_with_layout(
                    egui::vec2(label_w, pad),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        if index == 0 || index == 2 {
                            ui.label(caption);
                        }
                    },
                );
                for slot in row {
                    self.paint_pad(ui, slot, pad);
                    ui.add_space(gap);
                }
            });
            ui.add_space(gap);
        }
    }

    fn paint_pad(&mut self, ui: &mut egui::Ui, slot: usize, size: f32) {
        let filled = self.slot_has_audio(slot);
        let fill = if filled { LIT } else { DIM };
        let ink = if filled { GROUND } else { PAPER };
        let name = trim_name(&self.pad_name(slot), 10);
        let text = if name.is_empty() {
            format!("{}", slot + 1)
        } else {
            format!("{}\n{name}", slot + 1)
        };
        let mut button = egui::Button::new(egui::RichText::new(text).color(ink).size(16.0))
            .min_size(egui::vec2(size, size))
            .fill(fill);
        if self.selected_slot == Some(slot) {
            button = button.stroke(egui::Stroke::new(2.0, MARK));
        }
        let response = ui.add(button.sense(egui::Sense::click_and_drag()));
        self.pad_rects[slot] = response.rect;
        if let Some(path) = response.dnd_release_payload::<PathBuf>() {
            self.place_on_pad(path.as_ref().clone(), slot);
        } else if response.clicked() {
            self.browser_keys = false;
            self.select_pad(slot);
            if slot < kit::MELODIC_SLOTS && self.pack.melodic(slot).is_some() {
                self.play_melodic(slot);
            }
        }
        if response.drag_stopped() {
            if let Some(pos) = ui.input(|input| input.pointer.interact_pos()) {
                if !response.rect.contains(pos) {
                    self.drop_pad(slot, pos);
                }
            }
        }
    }

    fn pad_name(&self, slot: usize) -> String {
        if slot < kit::MELODIC_SLOTS {
            self.pack
                .melodic(slot)
                .map(|clip| clip.name.clone())
                .unwrap_or_default()
        } else {
            match self.pack.drum(slot - kit::MELODIC_SLOTS) {
                Some(kit) if !kit.is_empty() => format!("{} hits", kit.hit_count()),
                _ => String::new(),
            }
        }
    }

    fn select_pad(&mut self, slot: usize) {
        self.selected_slot = Some(slot);
        if self.design_slot != slot {
            self.design_slot = slot;
            self.chosen_hit = None;
            self.selection.clear();
            self.gesture = None;
            self.before_edit = None;
            self.row_lock = None;
        }
    }

    fn file_column(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        let column_h = ui.available_height();
        if let Some(err) = &self.folder_error {
            ui.colored_label(egui::Color32::from_rgb(180, 40, 40), err);
        }
        if let Some(err) = &self.device_error {
            ui.colored_label(egui::Color32::from_rgb(180, 40, 40), err);
        }
        ui.horizontal(|ui| {
            ui.label("Files");
            ui.toggle_value(&mut self.file_preview, "Preview");
            if ui.button("Choose folder").clicked() {
                self.choose_folder();
            }
        });
        // Header, the file buttons, and the routing block stay inside the column. The list takes what is left.
        let footer_h = 276.0;
        let list_h = (column_h - footer_h - 8.0).max(36.0);
        egui::ScrollArea::vertical()
            .id_salt("pack-files")
            .max_height(list_h)
            .auto_shrink([false, false])
            .scroll_source(egui::scroll_area::ScrollSource {
                scroll_bar: true,
                drag: egui::scroll_area::DragScroll::Never,
                mouse_wheel: true,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                if self.config.folder.is_none() {
                    ui.label("Choose a folder.");
                } else if self.files.is_empty() {
                    ui.label("No audio files in that folder.");
                }
                let mut chosen = None;
                for file in &self.files {
                    let on = self.selected.as_ref() == Some(&file.path);
                    let response = ui.add(
                        egui::Button::selectable(on, &file.label)
                            .sense(egui::Sense::click_and_drag())
                            .truncate(),
                    );
                    response.dnd_set_drag_payload(file.path.clone());
                    if on && self.follow_file {
                        response.scroll_to_me(None);
                        self.follow_file = false;
                    }
                    if response.clicked() {
                        chosen = Some(file.path.clone());
                    }
                    if response.dragged() {
                        if let Some(pos) = ui.ctx().pointer_interact_pos() {
                            let id = ui.make_persistent_id(("file-ghost", &file.path));
                            egui::Area::new(id)
                                .order(egui::Order::Tooltip)
                                .fixed_pos(pos)
                                .interactable(false)
                                .show(ui.ctx(), |ui| {
                                    ui.label(&file.label);
                                });
                        }
                    }
                }
                if let Some(path) = chosen {
                    self.browser_keys = true;
                    self.selected = Some(path.clone());
                    match self.classify(&path) {
                        Ok(scan::TransferKind::WholeMachine) => {
                            self.note = Note::Saved("This file is a full backup.".into());
                            self.open_backup(path);
                        }
                        Ok(scan::TransferKind::OnePad) => {
                            self.note = Note::None;
                            self.preview_file(path);
                        }
                        Err(err) => self.note = Note::Problem(err),
                    }
                }
            });
        ui.separator();
        ui.horizontal_wrapped(|ui| {
            let can_preview = self.selected.clone().is_some_and(|path| {
                matches!(self.classify(&path), Ok(scan::TransferKind::OnePad))
            }) && self.config.device.is_some()
                && !snap.is_busy();
            if ui
                .add_enabled(can_preview, egui::Button::new("Preview"))
                .clicked()
            {
                if let Some(path) = self.selected.clone() {
                    self.preview_file(path);
                }
            }
            if ui.button("Put on pad").clicked() {
                if let Some(path) = self.selected.clone() {
                    self.put_file(path);
                } else {
                    self.note = Note::Problem("Choose a file first.".into());
                }
            }
            if ui.button("Clear pad").clicked() {
                if let Some(slot) = self.selected_slot {
                    self.clear_pad(slot);
                }
            }
            if ui
                .add_enabled(!self.pack.is_empty(), egui::Button::new("Clear all"))
                .clicked()
            {
                self.pack = kit::Pack::new();
                self.chosen_hit = None;
                self.note = Note::Saved("The pads are clear.".into());
            }
        });
        self.browser_footer(ui, snap);
    }

    fn browser_footer(&mut self, ui: &mut egui::Ui, snap: &Snapshot) {
        ui.separator();
        ui.checkbox(&mut self.ears_clear, "Headphones are unplugged");
        let width = ui.available_width();
        let transfer = self
            .config
            .transfer
            .clone()
            .unwrap_or_else(|| "No pack output".to_string());
        ui.horizontal(|ui| {
            ui.label("Out");
            egui::ComboBox::from_id_salt("pack-output")
                .selected_text(transfer)
                .width((width - 36.0).max(80.0))
                .truncate()
                .show_ui(ui, |ui| {
                    for name in &self.devices {
                        if ui
                            .selectable_label(self.config.transfer.as_deref() == Some(name), name)
                            .clicked()
                        {
                            self.config.transfer = Some(name.clone());
                            save_config(&self.config);
                        }
                    }
                });
        });
        let listen = self
            .config
            .device
            .clone()
            .unwrap_or_else(|| "No output device".to_string());
        ui.horizontal(|ui| {
            ui.label("Hear");
            egui::ComboBox::from_id_salt("output-device")
                .selected_text(listen)
                .width((width - 44.0).max(80.0))
                .truncate()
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
        });
        ui.horizontal(|ui| {
            let whole = self.selected.clone().is_some_and(|path| {
                matches!(self.classify(&path), Ok(scan::TransferKind::WholeMachine))
            });
            if whole {
                let can_send = self.ears_clear && self.config.transfer.is_some() && !snap.is_busy();
                if ui
                    .add_enabled(can_send, egui::Button::new("Send this transfer"))
                    .clicked()
                {
                    self.prompt = Prompt::Wipe;
                }
            } else {
                let can_send = self
                    .selected_slot
                    .is_some_and(|slot| self.slot_has_audio(slot))
                    && self.ears_clear
                    && self.config.transfer.is_some()
                    && !snap.is_busy();
                if ui
                    .add_enabled(can_send, egui::Button::new("Send"))
                    .clicked()
                {
                    self.send_pad();
                }
            }
            if ui.button("Refresh").clicked() {
                self.reload_devices();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Pack");
            ui.add(
                egui::TextEdit::singleline(&mut self.pack_name).desired_width((width - 120.0).max(60.0)),
            );
            if ui.button("Save pack").clicked() {
                self.save_pack();
            }
        });
        ui.horizontal(|ui| {
            if ui.button("Open clips").clicked() {
                self.open_clips();
            }
            if ui.button("Use in slot").clicked() {
                self.use_in_slot();
            }
        });
    }

    fn classify(&mut self, path: &Path) -> Result<scan::TransferKind, String> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("");
        let backup = name.to_ascii_lowercase().contains("backup");
        match self.seconds_of(path) {
            Ok(seconds) => Ok(scan::transfer_kind(seconds, name)),
            Err(_) if backup => Ok(scan::TransferKind::WholeMachine),
            Err(err) => Err(err),
        }
    }

    fn seconds_of(&mut self, path: &Path) -> Result<f64, String> {
        if let Some((cached, seconds)) = &self.length_cache {
            if cached == path {
                return Ok(*seconds);
            }
        }
        let seconds = play::media_seconds(path)?;
        self.length_cache = Some((path.to_path_buf(), seconds));
        Ok(seconds)
    }

    fn place_on_pad(&mut self, path: PathBuf, slot: usize) {
        self.select_pad(slot);
        match self.classify(&path) {
            Ok(scan::TransferKind::WholeMachine) => {
                let long = self
                    .length_cache
                    .as_ref()
                    .is_some_and(|(cached, seconds)| cached == &path && *seconds > 40.0);
                self.selected = Some(path);
                self.note = Note::Problem(if long {
                    "This is longer than the machine. It is a transfer, not a sample.".into()
                } else {
                    "This file is a backup. It is a transfer, not a sample.".into()
                });
            }
            Ok(scan::TransferKind::OnePad) => self.store_on_pad(path, slot, None),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn store_on_pad(&mut self, path: PathBuf, slot: usize, hit: Option<usize>) {
        match kit::load_clip(&path) {
            Ok(clip) => {
                let placed = if slot < kit::MELODIC_SLOTS {
                    self.pack.try_place_melodic(slot, clip)
                } else {
                    let drum = slot - kit::MELODIC_SLOTS;
                    let hit = match hit {
                        Some(hit) => hit,
                        None => {
                            let Some(hit) = self.pack.drum(drum).and_then(|kit| {
                                (0..kit::PADS).find(|hit| kit.get(*hit).is_none())
                            }) else {
                                self.note = Note::Problem("That drum slot is full.".into());
                                return;
                            };
                            hit
                        }
                    };
                    self.pack.try_place_hit(drum, hit, clip)
                };
                match placed {
                    Ok(()) => {
                        self.note = Note::None;
                        self.selected = Some(path);
                    }
                    Err(err) => self.note = Note::Problem(err.message()),
                }
            }
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn put_file(&mut self, path: PathBuf) {
        let Some(slot) = self.selected_slot else {
            self.note = Note::Problem("Choose a pad first.".into());
            return;
        };
        if slot >= kit::MELODIC_SLOTS {
            if let Some(hit) = self.chosen_hit {
                self.place_on_hit(path, slot, hit);
                return;
            }
        }
        self.place_on_pad(path, slot);
    }

    fn preview_file(&mut self, path: PathBuf) {
        match self.classify(&path) {
            Ok(scan::TransferKind::WholeMachine) => {
                self.note = Note::Problem(
                    "That file is a transfer. Preview plays a sound, not the signal.".into(),
                );
            }
            Ok(scan::TransferKind::OnePad) => match kit::load_clip(&path) {
                Ok(clip) => self.hear(clip.pcm),
                Err(err) => self.note = Note::Problem(err),
            },
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn hit_row(&mut self, ui: &mut egui::Ui, width: f32) {
        let Some(slot) = self.selected_slot else {
            return;
        };
        if slot < kit::MELODIC_SLOTS {
            return;
        }
        let drum = slot - kit::MELODIC_SLOTS;
        let width = width.min(ui.available_width());
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            ui.spacing_mut().button_padding = egui::vec2(0.0, 0.0);
            let gap = 4.0;
            let label_w = 44.0;
            let clear_w = 72.0;
            let hit_w = ((width - label_w - clear_w - gap * 17.0) / 16.0).max(8.0);
            ui.horizontal(|ui| {
                ui.set_max_width(width);
                ui.allocate_ui_with_layout(
                    egui::vec2(label_w, 22.0),
                    egui::Layout::left_to_right(egui::Align::Center),
                    |ui| {
                        ui.label("hits");
                    },
                );
                for hit in 0..kit::PADS {
                    let filled = self
                        .pack
                        .drum(drum)
                        .and_then(|kit| kit.get(hit))
                        .is_some();
                    let mut button = egui::Button::new(
                        egui::RichText::new(format!("{}", hit + 1))
                            .color(if filled { GROUND } else { PAPER }),
                    )
                    .fill(if filled { LIT } else { DIM });
                    if self.chosen_hit == Some(hit) {
                        button = button.stroke(egui::Stroke::new(2.0, MARK));
                    }
                    let response = ui.add_sized([hit_w, 22.0], button);
                    if let Some(path) = response.dnd_release_payload::<PathBuf>() {
                        self.place_on_hit(path.as_ref().clone(), slot, hit);
                    } else if response.clicked() {
                        let pcm = self
                            .pack
                            .drum(drum)
                            .and_then(|kit| kit.get(hit))
                            .map(|clip| clip.pcm.clone());
                        self.chosen_hit = Some(hit);
                        if let Some(pcm) = pcm {
                            self.hear(pcm);
                        }
                    }
                }
                if ui
                    .add_sized([clear_w, 22.0], egui::Button::new("Clear hit"))
                    .clicked()
                {
                    if let Some(hit) = self.chosen_hit {
                        self.pack.clear_hit(drum, hit);
                        self.note = Note::None;
                    }
                }
            });
        });
    }

    fn place_on_hit(&mut self, path: PathBuf, slot: usize, hit: usize) {
        self.select_pad(slot);
        match self.classify(&path) {
            Ok(scan::TransferKind::WholeMachine) => {
                self.selected = Some(path);
                self.note = Note::Problem(
                    "This file is a transfer, not a hit.".into(),
                );
            }
            Ok(scan::TransferKind::OnePad) => self.store_on_pad(path, slot, Some(hit)),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn clear_pad(&mut self, slot: usize) {
        if slot < kit::MELODIC_SLOTS {
            self.pack.clear_melodic(slot);
        } else {
            self.pack.clear_drum(slot - kit::MELODIC_SLOTS);
        }
        self.note = Note::None;
    }

    fn send_pad(&mut self) {
        let Some(slot) = self.selected_slot else {
            self.note = Note::Problem("Choose a pad first.".into());
            return;
        };
        let Some(device) = self.config.transfer.clone() else {
            self.note = Note::Problem("Choose a pack output first.".into());
            return;
        };
        self.mixer.stop();
        match self.pack.slot_pcm(slot) {
            Ok(Some(pcm)) => self.player.listen(pcm, kit::RATE, device),
            Ok(None) => self.note = Note::Problem("That pad is empty.".into()),
            Err(err) => self.note = Note::Problem(err),
        }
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

    fn listen_slot(&mut self) {
        let Some(slot) = self.selected_slot else {
            self.note = Note::Problem("Choose a slot first.".into());
            return;
        };
        match self.pack.slot_pcm(slot) {
            Ok(Some(pcm)) => self.hear(pcm),
            Ok(None) => self.note = Note::Problem("That slot is empty.".into()),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn play_melodic(&mut self, slot: usize) {
        if let Some(clip) = self.pack.melodic(slot) {
            self.hear(clip.pcm.clone());
        }
    }

    fn hear(&mut self, pcm: Vec<f32>) {
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        if let Err(err) = self.mixer.audition(&device, pcm) {
            self.note = Note::Problem(err);
        }
    }

    fn browse_keys(&mut self, ui: &mut egui::Ui) {
        if !self.browser_keys || ui.ctx().text_edit_focused() || self.files.is_empty() {
            return;
        }
        let down = ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowDown)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowRight)
        });
        let up = ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowUp)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::ArrowLeft)
        });
        if down {
            self.move_file(1);
        } else if up {
            self.move_file(-1);
        }
    }

    fn move_file(&mut self, delta: i32) {
        let Some(index) = self
            .files
            .iter()
            .position(|file| self.selected.as_ref() == Some(&file.path))
        else {
            return;
        };
        let next = index as i32 + delta;
        if next < 0 || next >= self.files.len() as i32 {
            return;
        }
        let path = self.files[next as usize].path.clone();
        self.selected = Some(path.clone());
        self.follow_file = true;
        if !self.file_preview {
            return;
        }
        if matches!(self.classify(&path), Ok(scan::TransferKind::OnePad)) {
            self.preview_file(path);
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
                self.note = match tone::write_clips(path, self.tempo, self.swing, &self.clips) {
                    Ok(()) => Note::Saved(format!("Saved {shown}.")),
                    Err(err) => Note::Problem(err),
                };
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
    fn design_view(&mut self, ui: &mut egui::Ui, snap: &Snapshot, width: f32) {
        let height = ui.available_height().max(80.0);
        let knobs_w = 248.0_f32.min(width * 0.34);
        let roll_w = (width - knobs_w - 8.0).max(80.0);
        ui.allocate_ui_with_layout(
            egui::vec2(width, height),
            egui::Layout::left_to_right(egui::Align::Min),
            |ui| {
                ui.allocate_ui_with_layout(
                    egui::vec2(knobs_w, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_max_width(knobs_w);
                        egui::ScrollArea::vertical()
                            .id_salt("clip-box")
                            .max_height(height)
                            .auto_shrink([false, false])
                            .show(ui, |ui| {
                                ui.set_max_width(knobs_w - 12.0);
                                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Wrap);
                                ui.horizontal_wrapped(|ui| {
                                    for preset in tone::Preset::ALL {
                                        let current = self.clips[self.design_slot].tone.preset;
                                        if ui
                                            .selectable_label(current == preset, preset.label())
                                            .clicked()
                                        {
                                            self.clips[self.design_slot].tone.preset = preset;
                                            self.clips[self.design_slot].tone.apply_preset();
                                        }
                                    }
                                });
                                self.tone_knobs(ui);
                                ui.horizontal_wrapped(|ui| {
                                    let draw = self.tool == Tool::Draw;
                                    if ui.selectable_label(draw, "Pencil").clicked() {
                                        self.tool = Tool::Draw;
                                    }
                                    if ui.selectable_label(!draw, "Arrow").clicked() {
                                        self.tool = Tool::Select;
                                    }
                                    for (grid, label) in [(1u8, "1/16"), (2, "1/8"), (4, "1/4")] {
                                        if ui.selectable_label(self.grid == grid, label).clicked() {
                                            self.grid = grid;
                                        }
                                    }
                                    ui.toggle_value(&mut self.fold, "Fold");
                                });
                                let drums = self.clips[self.design_slot].tone.preset.is_drums();
                                let drum_slot = self.design_slot >= kit::MELODIC_SLOTS;
                                ui.horizontal_wrapped(|ui| {
                                    if !drums && ui.button("Minor 7").clicked() {
                                        self.stamp_chord(false);
                                    }
                                    if !drums && ui.button("Minor 9").clicked() {
                                        self.stamp_chord(true);
                                    }
                                    if ui.button("Clear").clicked() {
                                        self.clear_roll();
                                    }
                                    if drums && drum_slot && ui.button("To pads").clicked() {
                                        self.bake_pads();
                                    }
                                    if drums && ui.button("Bounce").clicked() {
                                        self.bounce();
                                    }
                                    if ui.button("Lower").clicked() {
                                        self.shift_octave(-1);
                                    }
                                    if ui.button("Higher").clicked() {
                                        self.shift_octave(1);
                                    }
                                });
                            });
                    },
                );
                ui.allocate_ui_with_layout(
                    egui::vec2(roll_w, height),
                    egui::Layout::top_down(egui::Align::Min),
                    |ui| {
                        ui.set_max_width(roll_w);
                        ui.set_min_height(height);
                        let playhead = if snap.looping && snap.is_playing() {
                            Some(snap.fraction())
                        } else {
                            None
                        };
                        self.paint_roll(ui, playhead, height);
                    },
                );
            },
        );
    }

    fn design_keys(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        let redo = ui.input_mut(|input| {
            input.consume_key(
                egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
                egui::Key::Z,
            )
        });
        let undo = ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::Z));
        let duplicate =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::COMMAND, egui::Key::D));
        let delete = ui.input_mut(|input| {
            input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace)
        });
        let space =
            ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::Space));
        let draw = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::B));
        let select = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::V));
        let keys = ui.input_mut(|input| input.consume_key(egui::Modifiers::NONE, egui::Key::M));
        if redo {
            self.redo_edit();
        } else if undo {
            self.undo_edit();
        }
        if duplicate {
            self.duplicate_notes();
        }
        if delete {
            self.delete_selection();
        }
        if space {
            self.play_song();
        }
        if draw {
            self.tool = Tool::Draw;
        }
        if select {
            self.tool = Tool::Select;
        }
        if keys {
            self.keys_on = !self.keys_on;
        }
    }

    fn play_computer_keys(&mut self, ui: &mut egui::Ui) {
        if ui.ctx().text_edit_focused() {
            return;
        }
        let plain_octave = ui.input(|input| {
            !input.modifiers.command && !input.modifiers.ctrl && !input.modifiers.shift
        });
        if plain_octave && ui.input(|input| input.key_pressed(egui::Key::Z)) {
            self.shift_octave(-1);
        }
        if plain_octave && ui.input(|input| input.key_pressed(egui::Key::X)) {
            self.shift_octave(1);
        }
    }

    fn piano_row(&mut self, ui: &mut egui::Ui) {
        let mut held = None;
        let shift = ui.input(|input| input.modifiers.shift);
        let down = ui.input(|input| input.pointer.primary_down());
        ui.horizontal(|ui| {
            for semis in 0..12u8 {
                let pitch = self.key_root + semis;
                let black = matches!(semis, 1 | 3 | 6 | 8 | 10);
                let latched = self.latched.contains(&pitch);
                let label = note_name(pitch);
                let mut button = egui::Button::new(label).min_size(egui::vec2(if black { 28.0 } else { 36.0 }, 32.0));
                if latched {
                    button = button.fill(MARK);
                }
                let response = ui.add(button);
                if response.clicked() && shift {
                    if latched {
                        self.latched.retain(|held| *held != pitch);
                    } else {
                        self.latched.push(pitch);
                    }
                } else if down && response.hovered() && !shift {
                    held = Some(pitch);
                }
            }
        });
        self.pointer_pitch = held;
    }

    fn sync_chord(&mut self, ui: &mut egui::Ui) {
        if !self.piano_on {
            self.pointer_pitch = None;
        }
        if !self.keys_on || ui.ctx().text_edit_focused() {
            self.sounding.clear();
            return;
        }
        let mut pitches = Vec::new();
        if let Some(pitch) = self.pointer_pitch {
            pitches.push(pitch);
        }
        pitches.extend(self.latched.iter().copied());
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
            if ui.input(|input| input.key_down(key)) {
                pitches.push(self.key_root + semis);
            }
        }
        pitches.sort_unstable();
        pitches.dedup();
        if pitches == self.sounding {
            return;
        }
        let previous = self.sounding.clone();
        self.sounding = pitches;
        for pitch in &previous {
            if !self.sounding.contains(pitch) {
                self.mixer.note_off(*pitch as u64);
            }
        }
        let tone = self.clips[self.design_slot].tone.clone();
        for &pitch in &self.sounding {
            if previous.contains(&pitch) {
                continue;
            }
            let (pcm, damp) = tone::preview_ring(&tone, pitch);
            let Some(device) = self.config.device.clone() else {
                self.note = Note::Problem("Choose an output device first.".into());
                return;
            };
            if let Err(err) = self.mixer.note_on(&device, pitch as u64, pcm, damp) {
                self.note = Note::Problem(err);
                return;
            }
        }
    }

    fn open_backup(&mut self, path: PathBuf) {
        if self.backup_rx.is_some() {
            self.note = Note::Saved("Reading the backup.".into());
            return;
        }
        if self.pack.is_empty() {
            self.start_backup(path);
        } else {
            self.prompt = Prompt::ReplaceBackup(path);
        }
    }

    fn start_backup(&mut self, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        self.note = Note::Saved("This file is a full backup.".into());
        self.backup_rx = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(backup::open_backup(&path));
        });
    }

    fn poll_backup(&mut self) {
        let Some(rx) = &self.backup_rx else {
            return;
        };
        match rx.try_recv() {
            Ok(result) => {
                self.backup_rx = None;
                match result {
                    Ok(opened) => {
                        self.pack = opened.pack;
                        self.note = if opened.left_out > 0 {
                            Note::Problem(format!(
                                "{} slices did not fit in 40 seconds.",
                                opened.left_out
                            ))
                        } else {
                            Note::Saved("The backup is on the pads.".into())
                        };
                    }
                    Err(err) => self.note = Note::Problem(err),
                }
            }
            Err(mpsc::TryRecvError::Empty) => {}
            Err(mpsc::TryRecvError::Disconnected) => {
                self.backup_rx = None;
                self.note = Note::Problem("The backup could not be read.".into());
            }
        }
    }

    fn drop_pad(&mut self, source: usize, pos: egui::Pos2) {
        if let Some(dest) = self.pad_at(pos) {
            if dest != source {
                self.move_pad(source, dest);
            }
        } else {
            self.clear_pad(source);
        }
    }

    fn move_pad(&mut self, source: usize, dest: usize) {
        if source < kit::MELODIC_SLOTS && dest < kit::MELODIC_SLOTS {
            self.pack.swap_melodic(source, dest);
            self.select_pad(dest);
            return;
        }
        if source >= kit::MELODIC_SLOTS && dest >= kit::MELODIC_SLOTS {
            self.pack.swap_drum(source - kit::MELODIC_SLOTS, dest - kit::MELODIC_SLOTS);
            self.select_pad(dest);
            return;
        }
        if source < kit::MELODIC_SLOTS {
            let Some(clip) = self.pack.take_melodic(source) else {
                return;
            };
            let drum = dest - kit::MELODIC_SLOTS;
            let Some(hit) = self.pack.first_empty_hit(drum) else {
                let _ = self.pack.try_place_melodic(source, clip);
                self.note = Note::Problem("That drum slot is full.".into());
                return;
            };
            if self.pack.frames() + clip.frames() + kit::GAP_FRAMES > kit::MEMORY_FRAMES {
                let _ = self.pack.try_place_melodic(source, clip);
                self.note = Note::Problem("Only the room left in the 40 seconds can take that sound.".into());
                return;
            }
            if let Err(err) = self.pack.try_place_hit(drum, hit, clip) {
                self.note = Note::Problem(err.message());
            } else {
                self.select_pad(dest);
                self.note = Note::None;
            }
            return;
        }
        let drum = source - kit::MELODIC_SLOTS;
        if self.pack.hit_count_of(drum) != 1 {
            self.note = Note::Problem("That drum pad has more than one hit.".into());
            return;
        }
        let Some(hit) = (0..kit::PADS).find(|hit| {
            self.pack.drum(drum).and_then(|kit| kit.get(*hit)).is_some()
        }) else {
            return;
        };
        let Some(clip) = self.pack.take_hit(drum, hit) else {
            return;
        };
        let previous = self.pack.take_melodic(dest);
        if let Err(err) = self.pack.try_place_melodic(dest, clip) {
            if let Some(previous) = previous {
                let _ = self.pack.try_place_melodic(dest, previous);
            }
            self.note = Note::Problem(err.message());
            return;
        }
        if let Some(previous) = previous {
            if self.pack.try_place_hit(drum, hit, previous).is_err() {
                self.note = Note::Problem("That drum slot is full.".into());
                return;
            }
        }
        self.select_pad(dest);
        self.note = Note::None;
    }

    fn shift_octave(&mut self, direction: i32) {
        let next = self.key_root as i32 + direction * 12;
        if (36..=60).contains(&next) {
            self.key_root = next as u8;
        }
    }

    fn stamp_chord(&mut self, ninth: bool) {
        let slot = self.design_slot;
        let root = self.key_root;
        let before = self.clips[slot].roll.clone();
        let result = if ninth {
            self.clips[slot].roll.stamp_minor9(root)
        } else {
            self.clips[slot].roll.stamp_minor7(root)
        };
        self.gesture = None;
        self.before_edit = None;
        match result {
            Ok(()) => {
                self.history.push(slot, before);
                self.note = Note::None;
            }
            Err(err) => self.note = Note::Problem(err.message()),
        }
    }

    fn clear_roll(&mut self) {
        let slot = self.design_slot;
        if !self.clips[slot].roll.is_empty() {
            self.history.push(slot, self.clips[slot].roll.clone());
        }
        self.clips[slot].roll.clear();
        self.selection.clear();
        self.gesture = None;
        self.before_edit = None;
        self.note = Note::None;
    }

    fn undo_edit(&mut self) {
        self.gesture = None;
        self.before_edit = None;
        self.row_lock = None;
        if let Some(slot) = self.history.undo(&mut self.clips) {
            self.design_slot = slot;
            self.selection.clear();
            self.note = Note::None;
        }
    }

    fn redo_edit(&mut self) {
        self.gesture = None;
        self.before_edit = None;
        self.row_lock = None;
        if let Some(slot) = self.history.redo(&mut self.clips) {
            self.design_slot = slot;
            self.selection.clear();
            self.note = Note::None;
        }
    }

    fn duplicate_notes(&mut self) {
        let slot = self.design_slot;
        let before = self.clips[slot].roll.clone();
        match self.clips[slot].roll.duplicate(&self.selection) {
            Ok(()) => {
                if self.clips[slot].roll != before {
                    self.history.push(slot, before);
                }
                self.note = Note::None;
            }
            Err(err) => self.note = Note::Problem(err.message()),
        }
    }

    fn delete_selection(&mut self) {
        if self.selection.is_empty() {
            return;
        }
        let slot = self.design_slot;
        self.history.push(slot, self.clips[slot].roll.clone());
        let selection = std::mem::take(&mut self.selection);
        self.clips[slot].roll.remove_indices(&selection);
        self.note = Note::None;
    }

    fn preview_pitch(&mut self, pitch: u8) {
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        let pcm = tone::preview(&self.clips[self.design_slot].tone, pitch);
        self.player.listen(pcm, kit::RATE, device);
    }

    fn listen_roll(&mut self) {
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        let slot = self.design_slot;
        match tone::render_swung(
            &self.clips[slot].tone,
            &self.clips[slot].roll,
            self.tempo,
            self.swing,
        ) {
            Ok(pcm) => {
                self.note = Note::None;
                self.player.listen(pcm, kit::RATE, device);
            }
            Err(err) => self.note = Note::Problem(err.message()),
        }
    }

    fn play_song(&mut self) {
        let Some(device) = self.config.device.clone() else {
            self.note = Note::Problem("Choose an output device first.".into());
            return;
        };
        match tone::mix_bars(&self.clips, self.tempo, self.swing) {
            Ok(pcm) => {
                self.note = Note::None;
                self.mixer.stop();
                self.player.listen_loop(pcm, kit::RATE, device);
            }
            Err(err) => self.note = Note::Problem(err.message()),
        }
    }

    fn use_in_slot(&mut self) {
        let slot = self.design_slot;
        let tempo = self.tempo;
        let swing = self.swing;
        let tone = self.clips[slot].tone.clone();
        let roll = self.clips[slot].roll.clone();
        match tone::place_swung(&mut self.pack, slot, &tone, &roll, tempo, swing) {
            Ok(()) => self.note = Note::Saved(format!("In slot {}.", slot + 1)),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn bake_pads(&mut self) {
        let slot = self.design_slot;
        let roll = self.clips[slot].roll.clone();
        match tone::bake_to_pads(&mut self.pack, slot, &roll) {
            Ok(()) => self.note = Note::Saved(format!("Pads in slot {}.", slot + 1)),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn bounce(&mut self) {
        let slot = self.design_slot;
        let tempo = self.tempo;
        let swing = self.swing;
        let tone = self.clips[slot].tone.clone();
        let roll = self.clips[slot].roll.clone();
        match tone::bounce_loop(&mut self.pack, slot, &tone, &roll, tempo, swing) {
            Ok(()) => self.note = Note::Saved(format!("Loop in slot {}.", slot + 1)),
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn open_clips(&mut self) {
        let mut dialog = rfd::FileDialog::new()
            .set_title("Open clips")
            .add_filter("Clips", &["json"]);
        if let Some(folder) = &self.config.folder {
            dialog = dialog.set_directory(folder);
        }
        let Some(path) = dialog.pick_file() else {
            return;
        };
        match tone::read_clips(&path) {
            Ok((tempo, swing, clips)) => {
                self.tempo = tempo;
                self.swing = swing;
                self.clips = clips;
                self.selection.clear();
                self.gesture = None;
                self.before_edit = None;
                self.row_lock = None;
                self.history = tone::History::new();
                self.note = Note::Saved("Opened the clips.".into());
            }
            Err(err) => self.note = Note::Problem(err),
        }
    }

    fn tone_knobs(&mut self, ui: &mut egui::Ui) {
        let preset = self.clips[self.design_slot].tone.preset;
        if preset.is_rhodes() {
            let knobs = &mut self.clips[self.design_slot].tone.rhodes;
            fit_slider(ui, egui::Slider::new(&mut knobs.tone, 0.0..=1.0).text("Tone"));
            fit_slider(ui, egui::Slider::new(&mut knobs.click, 0.0..=1.0).text("Click"));
            fit_slider(ui, egui::Slider::new(&mut knobs.tremolo, 0.0..=1.0).text("Tremolo"));
            fit_slider(ui, egui::Slider::new(&mut knobs.tremolo_rate, 2.0..=8.0).text("Tremolo rate"));
            fit_slider(ui, egui::Slider::new(&mut knobs.chorus, 0.0..=1.0).text("Chorus"));
            fit_slider(ui, egui::Slider::new(&mut knobs.tape, 0.0..=1.0).text("Tape"));
            fit_slider(ui, egui::Slider::new(&mut knobs.decay, 0.15..=4.0).text("Decay"));
        } else if preset.is_synth() {
            ui.horizontal_wrapped(|ui| {
                ui.label("Wave A");
                wave_box(
                    ui,
                    "wave-a",
                    &mut self.clips[self.design_slot].tone.synth.wave_a,
                );
                ui.label("Wave B");
                wave_box(
                    ui,
                    "wave-b",
                    &mut self.clips[self.design_slot].tone.synth.wave_b,
                );
                ui.label("B octave");
                for octave in [-1, 0, 1] {
                    if ui
                        .selectable_label(
                            self.clips[self.design_slot].tone.synth.octave_b == octave,
                            octave.to_string(),
                        )
                        .clicked()
                    {
                        self.clips[self.design_slot].tone.synth.octave_b = octave;
                    }
                }
            });
            let knobs = &mut self.clips[self.design_slot].tone.synth;
            fit_slider(ui, egui::Slider::new(&mut knobs.detune, -40.0..=40.0).text("Detune"));
            fit_slider(ui, egui::Slider::new(&mut knobs.b_mix, 0.0..=1.0).text("B"));
            fit_slider(ui, egui::Slider::new(&mut knobs.noise, 0.0..=1.0).text("Noise"));
            fit_slider(
                ui,
                egui::Slider::new(&mut knobs.cutoff, 40.0..=12_000.0)
                    .logarithmic(true)
                    .text("Cutoff"),
            );
            fit_slider(ui, egui::Slider::new(&mut knobs.resonance, 0.0..=1.0).text("Resonance"));
            fit_slider(ui, egui::Slider::new(&mut knobs.filter_env, 0.0..=4.0).text("Filter envelope"));
            fit_slider(ui, egui::Slider::new(&mut knobs.attack, 0.001..=1.5).text("Attack"));
            fit_slider(ui, egui::Slider::new(&mut knobs.decay, 0.05..=2.0).text("Decay"));
            fit_slider(ui, egui::Slider::new(&mut knobs.sustain, 0.0..=1.0).text("Sustain"));
            fit_slider(ui, egui::Slider::new(&mut knobs.chorus, 0.0..=1.0).text("Chorus"));
            fit_slider(ui, egui::Slider::new(&mut knobs.tape, 0.0..=1.0).text("Tape"));
        } else if preset.is_pluck() {
            let knobs = &mut self.clips[self.design_slot].tone.pluck;
            fit_slider(ui, egui::Slider::new(&mut knobs.tone, 0.0..=1.0).text("Tone"));
            fit_slider(ui, egui::Slider::new(&mut knobs.decay, 0.05..=2.0).text("Decay"));
            fit_slider(ui, egui::Slider::new(&mut knobs.mute, 0.0..=1.0).text("Mute"));
            fit_slider(ui, egui::Slider::new(&mut knobs.chorus, 0.0..=1.0).text("Chorus"));
            fit_slider(ui, egui::Slider::new(&mut knobs.tape, 0.0..=1.0).text("Tape"));
        } else if preset.is_eight() {
            let knobs = &mut self.clips[self.design_slot].tone.eight;
            fit_slider(ui, egui::Slider::new(&mut knobs.decay, 0.05..=3.0).text("Decay"));
            fit_slider(ui, egui::Slider::new(&mut knobs.punch, 0.0..=1.0).text("Punch"));
            fit_slider(ui, egui::Slider::new(&mut knobs.click, 0.0..=1.0).text("Click"));
            fit_slider(ui, egui::Slider::new(&mut knobs.drive, 0.0..=1.0).text("Drive"));
        } else {
            ui.label(
                "Kick, snare, closed hat, open hat, clap, rim, shaker, perc. One row is one pad.",
            );
        }
    }

    fn paint_roll(&mut self, ui: &mut egui::Ui, playhead: Option<f32>, height: f32) {
        let slot = self.design_slot;
        let drums = self.clips[slot].tone.preset.is_drums();
        let rows = if let Some(locked) = &self.row_lock {
            locked.clone()
        } else {
            roll_rows(&self.clips[slot].roll, drums, self.fold)
        };
        let cell_w = ((ui.available_width() - LABEL_W - 8.0) / f32::from(tone::STEPS)).max(10.0);
        let size = egui::vec2(
            LABEL_W + f32::from(tone::STEPS) * cell_w,
            rows.len() as f32 * CELL_H,
        );
        egui::ScrollArea::vertical()
            .id_salt("piano-roll")
            .scroll_source(egui::scroll_area::ScrollSource::MOUSE_WHEEL)
            .max_height(height)
            .max_width(ui.available_width())
            .show(ui, |ui| {
                let (rect, response) = ui.allocate_exact_size(size, egui::Sense::click_and_drag());
                ui.painter().rect_filled(
                    rect,
                    0.0,
                    egui::Color32::from_rgb(0x12, 0x06, 0x0c),
                );
                let clip = ui.clip_rect();
                self.edit_roll(ui, rect, clip, &rows, cell_w);
                let selected = self.selection.clone();
                draw_roll(
                    ui,
                    rect,
                    &self.clips[self.design_slot].roll,
                    &rows,
                    drums,
                    &selected,
                    playhead,
                    cell_w,
                );
                // The drag response keeps the pointer claim so the page does not take it.
                let _ = response;
            });
    }

    fn edit_roll(
        &mut self,
        ui: &mut egui::Ui,
        rect: egui::Rect,
        clip: egui::Rect,
        rows: &[u8],
        cell_w: f32,
    ) {
        let pressed = ui.input(|input| input.pointer.primary_pressed());
        let down = ui.input(|input| input.pointer.primary_down());
        let released = ui.input(|input| input.pointer.primary_released());
        let pos = ui.input(|input| input.pointer.interact_pos());
        let shift = ui.input(|input| input.modifiers.shift);
        let slot = self.design_slot;
        let grid = self.grid.max(1);
        let drums = self.clips[slot].tone.preset.is_drums();
        let (low, high) = if drums {
            (0, 7)
        } else {
            (tone::LOW, tone::HIGH)
        };

        if released {
            self.finish_gesture();
        }

        let Some(pos) = pos else {
            return;
        };
        if !clip.contains(pos) {
            return;
        }

        if pressed {
            self.browser_keys = false;
            if let Some(pitch) = label_pitch(rect, pos, rows) {
                self.preview_pitch(pitch);
                return;
            }
        }

        if let Some((pitch, raw_step)) = cell_at(rect, pos, rows, cell_w) {
            let step = snap_floor(raw_step, grid);
            if pressed {
                if self.fold {
                    self.row_lock = Some(rows.to_vec());
                }
                match self.tool {
                    Tool::Draw => self.draw_press(pitch, raw_step, step, grid, drums),
                    Tool::Select => {
                        self.select_press(rect, pos, pitch, raw_step, step, shift, cell_w);
                    }
                }
            } else if down {
                self.drag(pitch, step, grid, low, high);
            }
        }
    }

    fn draw_press(&mut self, pitch: u8, raw_step: u8, step: u8, grid: u8, drums: bool) {
        let slot = self.design_slot;
        self.selection.clear();
        if self.clips[slot].roll.covers(pitch, raw_step) {
            self.history.push(slot, self.clips[slot].roll.clone());
            self.clips[slot].roll.remove_covering(pitch, raw_step);
            self.before_edit = None;
            self.gesture = None;
            self.note = Note::None;
            return;
        }
        self.before_edit = Some(self.clips[slot].roll.clone());
        let started = if drums {
            self.clips[slot].roll.try_start_pad(pitch, step)
        } else {
            self.clips[slot].roll.try_start(pitch, step)
        };
        match started {
            Ok(index) => {
                let end = step.saturating_add(grid - 1).min(tone::STEPS - 1);
                let _ = self.clips[slot].roll.try_extend(index, end);
                self.gesture = Some(Gesture::Draw { index, pitch });
                self.note = Note::None;
            }
            Err(err) => {
                self.before_edit = None;
                self.gesture = None;
                self.note = Note::Problem(err.message());
            }
        }
    }

    fn select_press(
        &mut self,
        rect: egui::Rect,
        pos: egui::Pos2,
        pitch: u8,
        raw_step: u8,
        step: u8,
        shift: bool,
        cell_w: f32,
    ) {
        let slot = self.design_slot;
        let Some(index) = self.clips[slot].roll.index_covering(pitch, raw_step) else {
            if !shift {
                self.selection.clear();
            }
            return;
        };
        if shift {
            if let Some(at) = self.selection.iter().position(|item| *item == index) {
                self.selection.remove(at);
            } else {
                self.selection.push(index);
            }
            return;
        }
        if !self.selection.contains(&index) {
            self.selection.clear();
            self.selection.push(index);
        }
        let note = self.clips[slot].roll.notes()[index];
        let base = self.clips[slot].roll.clone();
        self.before_edit = Some(base.clone());
        if on_note_edge(rect, &note, pos, cell_w) {
            self.gesture = Some(Gesture::Resize { index, base });
        } else {
            self.gesture = Some(Gesture::Move {
                origin_step: step,
                origin_pitch: pitch,
                base,
                indices: self.selection.clone(),
            });
        }
    }

    fn drag(&mut self, pitch: u8, step: u8, grid: u8, low: u8, high: u8) {
        let slot = self.design_slot;
        let Some(gesture) = self.gesture.clone() else {
            return;
        };
        match gesture {
            Gesture::Draw {
                index,
                pitch: origin,
            } => {
                if pitch != origin {
                    return;
                }
                let end = step.saturating_add(grid - 1).min(tone::STEPS - 1);
                if let Err(err) = self.clips[slot].roll.try_extend(index, end) {
                    self.note = Note::Problem(err.message());
                    self.gesture = None;
                }
            }
            Gesture::Move {
                origin_step,
                origin_pitch,
                base,
                indices,
            } => {
                let mut trial = base;
                let delta_step = i32::from(step) - i32::from(origin_step);
                let delta_pitch = i32::from(pitch) - i32::from(origin_pitch);
                if trial
                    .try_shift(&indices, delta_step, delta_pitch, low, high)
                    .is_ok()
                {
                    self.clips[slot].roll = trial;
                }
            }
            Gesture::Resize { index, base } => {
                let start = base.notes().get(index).map(|note| note.start).unwrap_or(0);
                let mut length = if step >= start {
                    step - start + grid
                } else {
                    grid
                };
                if u16::from(start) + u16::from(length) > u16::from(tone::STEPS) {
                    length = tone::STEPS - start;
                }
                let mut trial = base;
                if trial.try_set_length(index, length.max(1)).is_ok() {
                    self.clips[slot].roll = trial;
                }
            }
        }
    }

    fn finish_gesture(&mut self) {
        self.gesture = None;
        self.row_lock = None;
        let slot = self.design_slot;
        if let Some(before) = self.before_edit.take() {
            if before != self.clips[slot].roll {
                self.history.push(slot, before);
            }
        }
    }
}

fn roll_rows(roll: &tone::Roll, drums: bool, fold: bool) -> Vec<u8> {
    let mut rows: Vec<u8> = if drums {
        (0..8).rev().collect()
    } else {
        (tone::LOW..=tone::HIGH).rev().collect()
    };
    if fold {
        rows.retain(|pitch| roll.notes().iter().any(|note| note.pitch == *pitch));
        if rows.is_empty() {
            rows = if drums {
                (0..8).rev().collect()
            } else {
                (tone::LOW..=tone::HIGH).rev().collect()
            };
        }
    }
    rows
}

fn draw_roll(
    ui: &egui::Ui,
    rect: egui::Rect,
    roll: &tone::Roll,
    rows: &[u8],
    drums: bool,
    selected: &[usize],
    playhead: Option<f32>,
    cell_w: f32,
) {
    let painter = ui.painter();
    painter.rect_filled(rect, 0.0, ui.visuals().extreme_bg_color);
    for (row, pitch) in rows.iter().copied().enumerate() {
        let y = rect.top() + row as f32 * CELL_H;
        let row_rect = egui::Rect::from_min_size(
            egui::pos2(rect.left() + LABEL_W, y),
            egui::vec2(f32::from(tone::STEPS) * cell_w, CELL_H),
        );
        if !drums && is_black(pitch) {
            painter.rect_filled(row_rect, 0.0, egui::Color32::from_black_alpha(40));
        }
        let text = if drums {
            tone::DRUM_NAMES
                .get(usize::from(pitch))
                .copied()
                .unwrap_or("")
                .to_string()
        } else if pitch % 12 == 0 {
            note_name(pitch)
        } else {
            String::new()
        };
        if !text.is_empty() {
            painter.text(
                egui::pos2(rect.left() + 2.0, y + CELL_H * 0.5),
                egui::Align2::LEFT_CENTER,
                text,
                egui::FontId::proportional(11.0),
                ui.visuals().text_color(),
            );
        }
    }
    for step in 0..tone::STEPS {
        let x = rect.left() + LABEL_W + f32::from(step) * cell_w;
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
    for (index, note) in roll.notes().iter().enumerate() {
        let Some(row) = rows.iter().position(|pitch| *pitch == note.pitch) else {
            continue;
        };
        let x = rect.left() + LABEL_W + f32::from(note.start) * cell_w + 1.0;
        let y = rect.top() + row as f32 * CELL_H + 1.0;
        let width = f32::from(note.length) * cell_w - 2.0;
        let color = if selected.contains(&index) {
            egui::Color32::from_rgb(244, 214, 150)
        } else {
            egui::Color32::from_rgb(214, 168, 92)
        };
        painter.rect_filled(
            egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(width.max(2.0), CELL_H - 2.0)),
            2.0,
            color,
        );
    }
    if let Some(fraction) = playhead {
        let x = rect.left() + LABEL_W + fraction.clamp(0.0, 1.0) * f32::from(tone::STEPS) * cell_w;
        painter.line_segment(
            [egui::pos2(x, rect.top()), egui::pos2(x, rect.bottom())],
            egui::Stroke::new(1.5, egui::Color32::WHITE),
        );
    }
}

fn cell_at(rect: egui::Rect, pos: egui::Pos2, rows: &[u8], cell_w: f32) -> Option<(u8, u8)> {
    if !rect.contains(pos) {
        return None;
    }
    let x = pos.x - rect.left() - LABEL_W;
    let y = pos.y - rect.top();
    if x < 0.0 || y < 0.0 {
        return None;
    }
    let step = (x / cell_w) as u8;
    let row = (y / CELL_H) as usize;
    if step >= tone::STEPS || row >= rows.len() {
        return None;
    }
    Some((rows[row], step))
}

fn label_pitch(rect: egui::Rect, pos: egui::Pos2, rows: &[u8]) -> Option<u8> {
    if !rect.contains(pos) {
        return None;
    }
    let x = pos.x - rect.left();
    let y = pos.y - rect.top();
    if x < 0.0 || x >= LABEL_W || y < 0.0 {
        return None;
    }
    let row = (y / CELL_H) as usize;
    rows.get(row).copied()
}

fn on_note_edge(rect: egui::Rect, note: &tone::Note, pos: egui::Pos2, cell_w: f32) -> bool {
    let end_x = rect.left() + LABEL_W + f32::from(note.start + note.length) * cell_w;
    pos.x >= end_x - 6.0 && pos.x <= end_x + 2.0
}

fn snap_floor(step: u8, grid: u8) -> u8 {
    let grid = grid.max(1);
    (step / grid) * grid
}

fn is_black(pitch: u8) -> bool {
    matches!(pitch % 12, 1 | 3 | 6 | 8 | 10)
}

fn fit_slider(ui: &mut egui::Ui, slider: egui::Slider<'_>) {
    ui.allocate_ui_with_layout(
        egui::vec2(168.0, 20.0),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            ui.spacing_mut().slider_width = 70.0;
            ui.add(slider);
        },
    );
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
        if snap.is_busy() && matches!(self.prompt, Prompt::Wipe) {
            self.prompt = Prompt::None;
        }
        match self.prompt {
            Prompt::None => {}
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
                            if ui.button("Send").clicked() {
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
            Prompt::ReplaceBackup(ref path) => {
                let mut open = true;
                let mut replace = false;
                let mut cancel = false;
                let source = path.clone();
                egui::Window::new("Replace the pads?")
                    .collapsible(false)
                    .resizable(false)
                    .open(&mut open)
                    .show(ctx, |ui| {
                        ui.label("The pads already have sounds. This backup replaces them.");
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
                    self.prompt = Prompt::None;
                    self.start_backup(source);
                } else if cancel || !open {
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

fn trim_name(name: &str, max: usize) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if out.chars().count() == max {
            return out;
        }
        out.push(ch);
    }
    out
}

fn is_audio_path(path: &Path) -> bool {
    const AUDIO: &[&str] = &["wav", "wave", "flac", "aiff", "aif", "ogg", "mp3"];
    path.extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| AUDIO.iter().any(|want| ext.eq_ignore_ascii_case(want)))
}

fn apply_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = GROUND;
    visuals.window_fill = GROUND;
    visuals.extreme_bg_color = GROUND;
    visuals.override_text_color = Some(PAPER);
    visuals.selection.bg_fill = MARK;
    visuals.selection.stroke.color = PAPER;
    visuals.hyperlink_color = MARK;
    visuals.widgets.noninteractive.bg_fill = GROUND;
    visuals.widgets.noninteractive.fg_stroke.color = PAPER;
    visuals.widgets.inactive.bg_fill = egui::Color32::from_rgb(0x2a, 0x14, 0x1c);
    visuals.widgets.inactive.fg_stroke.color = PAPER;
    visuals.widgets.hovered.bg_fill = egui::Color32::from_rgb(0x4a, 0x24, 0x32);
    visuals.widgets.hovered.fg_stroke.color = PAPER;
    visuals.widgets.active.bg_fill = MARK;
    visuals.widgets.active.fg_stroke.color = GROUND;
    ctx.set_visuals(visuals);
}

#[cfg(test)]
mod os_tests {
    use super::*;

    #[test]
    fn config_follows_the_operating_system() {
        let path = config_path().expect("a config directory");
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some("config.json")
        );
        let text = path.to_string_lossy().replace('\\', "/");
        assert!(text.contains("po33-loader"), "{text}");
        match std::env::consts::OS {
            "windows" => assert!(text.contains("ElegantVW"), "{text}"),
            "macos" => assert!(text.contains("Application Support"), "{text}"),
            "linux" => assert!(
                text.contains("/.config/") || std::env::var_os("XDG_CONFIG_HOME").is_some(),
                "{text}"
            ),
            other => panic!("Knock has no config layout for {other}"),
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
            .with_inner_size([1360.0, 820.0])
            .with_title("Knock"),
        ..Default::default()
    };
    eframe::run_native(
        "Knock",
        options,
        Box::new(|cc| {
            apply_theme(&cc.egui_ctx);
            Ok(Box::new(LoaderApp::new()))
        }),
    )
}
