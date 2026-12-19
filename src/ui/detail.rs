use super::{
    App, Screen,
    board::done_list,
    desktop::Pick,
    dialogs::Dialog,
    done, format,
    projects::favorite_button,
    scroll,
    state::Item,
    theme::{self, Weight, font},
    widgets::{
        Kind, action_row, button, check_row, chip, engine_badge, fact, focus_ring, icon_at,
        icon_button, label, menu_item, picture, separator, text_at,
    },
};
use crate::{
    Code,
    engines::{self, EngineFamily},
    i18n::I18n,
    launch,
};
use eframe::egui::{
    Align, Align2, Color32, CornerRadius, CursorIcon, Frame, Label, Layout, Margin, Popup, Rect,
    RichText, Role, Sense, Stroke, StrokeKind, Ui, Vec2, WidgetInfo, pos2, vec2,
};
use egui_phosphor::{fill, regular as icon};

const TASKS: usize = 6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Action {
    Launch,
    Board,
    History,
    Config,
    Packages,
    Folder,
    Logs,
    Edit,
    Tags,
    Stats,
    Notes,
    Clone,
    Switch,
    Clean,
    Backup,
    Commit,
    Remove,
    Delete,
}

pub const MENU: [(Action, &str, &str, &str); 18] = [
    (Action::Launch, "launch", icon::PLAY, "contextMenu.launch"),
    (Action::Board, "kanban", icon::KANBAN, "contextMenu.kanban"),
    (
        Action::History,
        "gitHistory",
        icon::GIT_BRANCH,
        "contextMenu.gitHistory",
    ),
    (
        Action::Config,
        "editConfig",
        icon::SLIDERS_HORIZONTAL,
        "contextMenu.editConfig",
    ),
    (
        Action::Packages,
        "packages",
        icon::PACKAGE,
        "projects.packages",
    ),
    (
        Action::Folder,
        "showInExplorer",
        icon::FOLDER,
        "contextMenu.showInExplorer",
    ),
    (
        Action::Logs,
        "showLogs",
        icon::FILE_TEXT,
        "contextMenu.showLogs",
    ),
    (
        Action::Edit,
        "edit",
        icon::PENCIL_SIMPLE,
        "contextMenu.edit",
    ),
    (
        Action::Tags,
        "manageTags",
        icon::TAG,
        "contextMenu.manageTags",
    ),
    (Action::Notes, "notes", icon::NOTE, "contextMenu.notes"),
    (Action::Stats, "stats", icon::CHART_BAR, "contextMenu.stats"),
    (Action::Clone, "clone", icon::COPY, "contextMenu.clone"),
    (
        Action::Switch,
        "switchEngine",
        icon::SWAP,
        "contextMenu.switchEngine",
    ),
    (
        Action::Backup,
        "smartBackup",
        icon::ARCHIVE,
        "contextMenu.smartBackup",
    ),
    (
        Action::Commit,
        "gitAutoBackup",
        icon::GIT_COMMIT,
        "contextMenu.gitAutoBackup",
    ),
    (
        Action::Clean,
        "cleanCache",
        icon::BROOM,
        "contextMenu.cleanCache",
    ),
    (
        Action::Remove,
        "removeProject",
        icon::EYE_SLASH,
        "contextMenu.removeProject",
    ),
    (
        Action::Delete,
        "deleteProject",
        icon::TRASH,
        "contextMenu.deleteProject",
    ),
];

pub fn action_allowed(action: Action, family: EngineFamily) -> bool {
    let caps = engines::adapter(family).capabilities();
    match action {
        Action::Config => caps.config_editor || caps.plugins,
        Action::Packages => family == EngineFamily::Unity,
        Action::Switch => caps.switch_engine,
        Action::Logs => caps.logs_folder,
        Action::Clean => caps.clean_cache,
        Action::Stats => caps.stats,
        _ => true,
    }
}

fn menu_meta(
    action: Action,
    family: EngineFamily,
    icon: &'static str,
    key: &'static str,
) -> (&'static str, &'static str) {
    if action == Action::Config && family == EngineFamily::Godot {
        (icon::PUZZLE_PIECE, "projects.addons")
    } else {
        (icon, key)
    }
}

pub fn menu(app: &mut App, ui: &mut Ui, item: &Item) {
    let text = app.text.clone();
    let family = item.project.family;
    ui.set_width(250.0);
    ui.set_max_height(app.ctx.content_rect().height() - 32.0);
    ui.spacing_mut().item_spacing.y = 0.0;
    scroll("menu").auto_shrink(true).show(ui, |ui| {
        for (action, id, icon, key) in MENU {
            if !action_allowed(action, family)
                || app.settings.hidden_menu.iter().any(|hidden| hidden == id)
                || matches!(action, Action::Commit | Action::History) && !app.settings.git
            {
                continue;
            }
            let (icon, key) = menu_meta(action, family, icon, key);
            let color = if action == Action::Delete {
                theme::DANGER_TEXT
            } else {
                theme::TEXT_MID
            };
            if menu_item(ui, icon, text.t(key), color) {
                app.act(action, item);
            }
        }
    });
}

impl App {
    pub(super) fn launch(&mut self, item: &Item, arguments: Vec<String>) {
        let key = format!("launch {}", item.key);
        if self.running(&key) {
            return;
        }
        let path = item.project.path.clone();
        let engines = self.engines.clone();
        let locations = self.environment.locations;
        let name = item.project.name.clone();
        self.start(key, None, move |_| {
            launch::launch_project(&path, &locations(), &engines, &arguments)?;
            done(move |app| {
                let text = app.text.tf("projects.launching", &[("name", &name)]);
                app.notify(text, String::new(), false);
            })
        });
    }

    pub(super) fn busy(&self, item: &Item) -> bool {
        self.tasks
            .iter()
            .any(|task| task.key == item.key && task.label.is_some())
    }

    pub(super) fn act(&mut self, action: Action, item: &Item) {
        let changes = matches!(
            action,
            Action::Clone
                | Action::Switch
                | Action::Clean
                | Action::Backup
                | Action::Commit
                | Action::Delete
        );
        if changes && self.busy(item) {
            let text = self.t("projects.busy");
            self.notify(text, item.project.name.clone(), true);
            return;
        }
        let path = item.project.path.clone();
        match action {
            Action::Launch => self.launch(item, Vec::new()),
            Action::Board => self.open_page(Screen::Board, item),
            Action::History => self.open_page(Screen::History, item),
            Action::Config => self.open_page(Screen::Config, item),
            Action::Folder => self.quietly(move |_| launch::show_in_folder(&path)),
            Action::Logs => {
                self.quietly(move |_| launch::open(&launch::logs_folder(&path)?));
            }
            Action::Backup => self.pick = Some(Pick::Backup(Box::new(item.clone()))),
            _ => self.dialog = Some(Dialog::open(self, action, item)),
        }
    }
}

pub fn show(app: &mut App, ui: &mut Ui, item: &Item) {
    app.load_git(item);
    let text = app.text.clone();
    scroll("detail").show(ui, |ui| {
        ui.spacing_mut().item_spacing.y = 0.0;
        let pad = if app.wide() { 12 } else { 0 };
        let radius = if app.wide() {
            CornerRadius::same(12)
        } else {
            CornerRadius::ZERO
        };
        Frame::new()
            .inner_margin(Margin::symmetric(pad, pad))
            .show(ui, |ui| {
                let width = ui.available_width();
                let (hero, _) = ui.allocate_exact_size(vec2(width, width * 0.52), Sense::hover());
                let texture = app.thumbs.get(ui.ctx(), &item.project);
                picture(ui, hero, texture.as_ref(), radius);
                let badge = engine_label(app, item, &text);
                if item.project.engine_version.is_some() {
                    engine_badge(
                        ui,
                        hero.min + vec2(10.0, 10.0),
                        item.project.family,
                        &badge,
                        true,
                    );
                } else {
                    engine_badge(
                        ui,
                        hero.min + vec2(10.0, 10.0),
                        item.project.family,
                        item.project.family.badge(),
                        true,
                    );
                }
            });
        Frame::new()
            .inner_margin(Margin::symmetric(20, if app.wide() { 8 } else { 18 }))
            .show(ui, |ui| content(app, ui, item, &text));
    });
}

fn engine_label(app: &App, item: &Item, text: &I18n) -> String {
    let badge = item.project.family.badge();
    match &item.project.engine_version {
        Some(version) => super::engines::engine_of(item, &app.engines)
            .map_or(format!("{badge} {version}"), |engine| {
                format!("{badge} {}", engine.version)
            }),
        None => text.t("projects.unknownEngineVersion").to_string(),
    }
}

fn content(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let width = ui.available_width();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(width - 36.0);
            let name = RichText::new(&item.project.name)
                .font(theme::font(24.0, Weight::Bold))
                .color(theme::TEXT);
            ui.add(Label::new(name).truncate());
        });
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(32.0), Sense::hover());
        favorite_button(app, ui, rect, item, false);
    });
    ui.add_space(4.0);
    let folder = item.folder();
    let line = RichText::new(&folder).size(theme::SMALL);
    ui.add(Label::new(line.color(theme::TEXT_MUTED)).truncate())
        .on_hover_text(&folder);
    ui.add_space(14.0);
    launch_buttons(app, ui, item, text);
    ui.add_space(16.0);
    capability_grid(app, ui, item, text);
    ui.add_space(10.0);
    separator(ui, 6.0);
    facts(app, ui, item, text);

    let tags = app.data.tags.get(&item.key).cloned().unwrap_or_default();
    if !tags.is_empty() {
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = Vec2::splat(6.0);
            for tag in &tags {
                chip(ui, theme::tag_color(tag), tag, None);
            }
        });
    }
    tasks(app, ui, item, text);
    separator(ui, 12.0);
    note(app, ui, item, text);
    separator(ui, 12.0);

    let family = item.project.family;
    for action in [Action::History, Action::Folder, Action::Logs] {
        if !action_allowed(action, family) || action == Action::History && !app.settings.git {
            continue;
        }
        if let Some((_, _, icon, key)) = MENU.iter().find(|entry| entry.0 == action)
            && action_row(ui, icon, text.t(key), theme::TEXT_MID).clicked()
        {
            app.act(action, item);
        }
    }
    let more = action_row(
        ui,
        icon::DOTS_THREE,
        text.t("projects.more"),
        theme::TEXT_MID,
    );
    Popup::menu(&more).show(|ui| menu(app, ui, item));
    ui.add_space(12.0);
}

fn capability_grid(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let family = item.project.family;
    label(
        ui,
        text.t("projects.capabilities"),
        theme::SMALL,
        Weight::Semibold,
        theme::TEXT_MUTED,
    );
    ui.add_space(8.0);
    let tiles: [(Action, &str, &str); 4] = match family {
        EngineFamily::Unreal => [
            (
                Action::Config,
                icon::SLIDERS_HORIZONTAL,
                text.t("contextMenu.editConfig"),
            ),
            (
                Action::Switch,
                icon::SWAP,
                text.t("contextMenu.switchEngine"),
            ),
            (Action::Clean, icon::BROOM, text.t("contextMenu.cleanCache")),
            (
                Action::Backup,
                icon::ARCHIVE,
                text.t("contextMenu.smartBackup"),
            ),
        ],
        EngineFamily::Godot => [
            (
                Action::Config,
                icon::PUZZLE_PIECE,
                text.t("projects.addons"),
            ),
            (Action::Stats, icon::CHART_BAR, text.t("contextMenu.stats")),
            (Action::Clean, icon::BROOM, text.t("contextMenu.cleanCache")),
            (
                Action::Backup,
                icon::ARCHIVE,
                text.t("contextMenu.smartBackup"),
            ),
        ],
        EngineFamily::Unity => [
            (Action::Packages, icon::PACKAGE, text.t("projects.packages")),
            (Action::Stats, icon::CHART_BAR, text.t("contextMenu.stats")),
            (Action::Clean, icon::BROOM, text.t("contextMenu.cleanCache")),
            (
                Action::Backup,
                icon::ARCHIVE,
                text.t("contextMenu.smartBackup"),
            ),
        ],
    };
    let gap = 10.0;
    let total_w = ui.available_width();
    let tile_w = ((total_w - gap) / 2.0).max(80.0);
    let tile_h = 52.0;
    for row in tiles.chunks(2) {
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for &(action, icon, title) in row {
                let (rect, response) = ui.allocate_exact_size(vec2(tile_w, tile_h), Sense::click());
                response.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
                let fill = if response.hovered() {
                    theme::CARD_HOVER
                } else {
                    theme::CARD
                };
                ui.painter().rect(
                    rect,
                    10,
                    fill,
                    Stroke::new(1.0, theme::LINE),
                    StrokeKind::Inside,
                );
                icon_at(
                    ui,
                    pos2(rect.left() + 18.0, rect.center().y),
                    icon,
                    16.0,
                    ui.visuals().hyperlink_color,
                );
                text_at(
                    ui,
                    pos2(rect.left() + 34.0, rect.center().y),
                    Align2::LEFT_CENTER,
                    title,
                    font(12.5, Weight::Medium),
                    theme::TEXT,
                    rect.width() - 42.0,
                );
                focus_ring(ui, &response, 10);
                if response.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                    app.act(action, item);
                }
            }
        });
        ui.add_space(gap);
    }
}

fn launch_buttons(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let profiles = engines::adapter(item.project.family)
        .capabilities()
        .launch_profiles;
    if !profiles {
        let size = vec2(ui.available_width(), 44.0);
        if button(
            ui,
            Kind::Primary,
            Some(fill::PLAY),
            text.t("projects.launch"),
            size,
        )
        .clicked()
        {
            app.launch(item, Vec::new());
        }
        return;
    }
    ui.horizontal(|ui| {
        let size = vec2(ui.available_width() - 52.0, 44.0);
        let name = text.t("projects.launch");
        if button(ui, Kind::Primary, Some(fill::PLAY), name, size).clicked() {
            app.launch(item, Vec::new());
        }
        let name = text.t("projects.launchOptions");
        let size = vec2(44.0, 44.0);
        let options = icon_button(ui, icon::CARET_DOWN, name, size, theme::RAISED);
        Popup::menu(&options)
            .align(eframe::egui::RectAlign::BOTTOM_END)
            .show(|ui| {
                ui.set_width(280.0);
                ui.spacing_mut().item_spacing.y = 0.0;
                for profile in &item.project.launch_profiles {
                    let name = if profile.name.is_empty() {
                        &profile.args
                    } else {
                        &profile.name
                    };
                    if menu_item(ui, icon::PLAY, name, theme::TEXT_MID) {
                        app.launch(item, launch::split_arguments(&profile.args));
                    }
                }
                if item.project.launch_profiles.is_empty() {
                    Frame::new().inner_margin(Margin::same(8)).show(ui, |ui| {
                        let none = text.t("projects.noProfiles");
                        label(ui, none, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
                    });
                }
                let name = text.t("projects.editProfiles");
                if menu_item(ui, icon::PENCIL_SIMPLE, name, theme::TEXT_MID) {
                    app.act(Action::Edit, item);
                }
            });
    });
}

fn facts(app: &App, ui: &mut Ui, item: &Item, text: &I18n) {
    let engine = engine_label(app, item, text);
    fact(
        ui,
        Some(icon::VECTOR_THREE),
        text.t("projects.engine"),
        &engine,
    );
    if app.settings.git {
        let branch = match app.git.get(&item.key) {
            None => text.t("common.loading").to_string(),
            Some(Ok(status)) => status
                .branch
                .clone()
                .unwrap_or_else(|| text.t("git.detached").into()),
            Some(Err(error)) if error.code == Code::GitNotRepository => {
                text.t("projects.noRepository").to_string()
            }
            Some(Err(error)) => text.t(&error.code.key()).to_string(),
        };
        fact(
            ui,
            Some(icon::GIT_BRANCH),
            text.t("projects.branch"),
            &branch,
        );
        if let Some(Ok(status)) = app.git.get(&item.key)
            && status.changes > 0
        {
            let changes = super::projects::plural(app, "projects.changes", status.changes);
            fact(
                ui,
                Some(icon::GIT_DIFF),
                text.t("projects.changesTitle"),
                &changes,
            );
        }
    }
    let size = match app.data.size(item) {
        Some(size) => format::size(size, text),
        None => text.t("projects.measuring").to_string(),
    };
    fact(ui, Some(icon::HARD_DRIVE), text.t("projects.size"), &size);
}

fn tasks(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let board = app.data.boards.get(&item.key).cloned().unwrap_or_default();
    let board = &board;
    let finished = done_list(board).map(str::to_string);
    let cards: Vec<_> = board
        .lists
        .iter()
        .flat_map(|list| {
            let checked = finished.as_ref() == Some(&list.id);
            list.cards
                .iter()
                .map(move |card| (card.id.clone(), card.title.clone(), checked))
        })
        .collect();
    let open = board
        .lists
        .iter()
        .find(|list| finished.as_ref() != Some(&list.id))
        .map(|list| list.id.clone());
    separator(ui, 14.0);
    let total = cards.len();
    let count = cards.iter().filter(|card| card.2).count();
    ui.horizontal(|ui| {
        label(
            ui,
            text.t("projects.tasks"),
            theme::BODY,
            Weight::Semibold,
            theme::TEXT,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = text.t("kanban.open");
            let size = Vec2::splat(28.0);
            if icon_button(ui, icon::KANBAN, name, size, Color32::TRANSPARENT).clicked() {
                app.act(Action::Board, item);
            }
            let shown = if finished.is_some() {
                text.tf("projects.tasksDone", &[("done", &count), ("total", &total)])
            } else {
                total.to_string()
            };
            if total > 0 {
                let color = if finished.is_some() && count > 0 {
                    theme::SUCCESS
                } else {
                    theme::TEXT_MUTED
                };
                label(ui, &shown, theme::SMALL, Weight::Medium, color);
            }
        });
    });
    ui.add_space(4.0);
    if total == 0 {
        let none = text.t("kanban.noCards");
        label(ui, none, theme::BODY, Weight::Regular, theme::TEXT_MUTED);
    }
    for (id, title, checked) in cards.into_iter().take(TASKS) {
        let target = if checked { &open } else { &finished };
        let Some(target) = target.clone().filter(|_| finished.is_some()) else {
            let line = format!("•  {title}");
            let line = RichText::new(line).color(theme::TEXT_MID);
            ui.add(Label::new(line).truncate());
            ui.add_space(6.0);
            continue;
        };
        if check_row(ui, checked, &title) {
            app.change_board(item, |board| {
                board.move_card(&id, &target, usize::MAX);
            });
        }
    }
    if total > TASKS {
        let more = text.tf("projects.moreTasks", &[("count", &(total - TASKS))]);
        label(ui, &more, theme::SMALL, Weight::Regular, theme::TEXT_MUTED);
    }
}

fn note(app: &mut App, ui: &mut Ui, item: &Item, text: &I18n) {
    let note = app.data.notes.get(&item.key).cloned().unwrap_or_default();
    let mut open = false;
    ui.horizontal(|ui| {
        label(
            ui,
            text.t("projects.note"),
            theme::BODY,
            Weight::Semibold,
            theme::TEXT,
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let name = text.t("projects.editNote");
            let size = Vec2::splat(28.0);
            let clear = Color32::TRANSPARENT;
            open = icon_button(ui, icon::PENCIL_SIMPLE, name, size, clear).clicked();
        });
    });
    let (shown, color) = if note.trim().is_empty() {
        (text.t("projects.noNote"), theme::TEXT_MUTED)
    } else {
        (note.trim(), theme::TEXT_MID)
    };
    let mut lines: Vec<_> = shown.lines().take(6).collect();
    if shown.lines().count() > 6 {
        lines.push("…");
    }
    let line = RichText::new(lines.join("\n"))
        .color(color)
        .line_height(Some(21.0));
    let response = ui.add(Label::new(line).wrap().sense(Sense::click()));
    let response = response.on_hover_cursor(CursorIcon::PointingHand);
    if open || response.clicked() {
        app.act(Action::Notes, item);
    }
}

pub fn small_picture(app: &mut App, ui: &mut Ui, rect: Rect, item: &Item) {
    let texture = app.thumbs.get(ui.ctx(), &item.project);
    picture(ui, rect, texture.as_ref(), CornerRadius::same(6));
}
