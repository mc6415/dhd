//! Builds the window: path bar, the configured panes, and the status bar.

use std::path::{Path, PathBuf};

use dhd_config::{Action, Mode, Pane};
use dhd_core::fuzzy;
use dhd_core::{Entry, search};
use iced::widget::{
    Column, Row, Space, Stack, Text, button, column, container, mouse_area, opaque, rich_text, row,
    scrollable, span, svg, text, text_input,
};
use iced::{
    Alignment, Background, Border, Color, Element, Length, Padding, Point, border, mouse, window,
};

use dhd_config::look::Node;

use crate::app::{
    App, BULK_FIND_ID, BULK_REPLACE_ID, BulkRename, Frame, Hover, Message, PROMPT_ID, Prompt,
};
use crate::browser::Browser;
use crate::errand::{self, Errand};
use crate::format;
use crate::icons::Icon;
use crate::pick::{self, Pick};
use crate::picker::{self, Picker};
use crate::previewer::Content;
use crate::style::Part;

/// Rows rendered beyond each edge of the visible part of the file list.
const OVERSCAN: usize = 4;
/// In a grid: the room above a cell's picture, between it and the name,
/// and under the name; and the gap round each cell.
const CELL_TOP: f32 = 8.0;
const CELL_GAP: f32 = 6.0;
const CELL_BOTTOM: f32 = 6.0;
const CELL_SPACE: f32 = 2.0;
/// How many lines a name may take under its picture.
const CELL_LINES: f32 = 2.0;

/// The shape of a list drawn as a grid of icons.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Grid {
    /// How many cells there are to a row.
    pub columns: usize,
    pub cell_width: f32,
    pub cell_height: f32,
    /// How many pixels across the pictures are.
    pub icon: f32,
}
const SIDE_PADDING: f32 = 12.0;
/// How wide the panel of running operations is, where there is room.
const JOBS_WIDTH: f32 = 360.0;
/// How many operations it lists before saying only how many more there are.
const JOBS_SHOWN: usize = 4;
/// How thick a bar in it is.
const JOB_BAR: f32 = 6.0;
/// How far the rounded highlight of a row stops short of the pane's edges.
const PILL_INSET: f32 = 6.0;
/// The room between two lines of the sidebar.
const SIDEBAR_GAP: f32 = 2.0;
/// Between an icon and the name beside it.
const ICON_GAP: f32 = 9.0;
/// How near the window's edge a press resizes it.
const RESIZE_EDGE: f32 = 5.0;
const RESIZE_CORNER: f32 = 14.0;
/// Extra room on the right of the file list so the scrollbar, which is drawn
/// over the content, never covers the last column.
const SCROLLBAR_GUTTER: f32 = 10.0;
/// Gives a folder in the sidebar its menu, on a right click.
fn with_menu<'a>(entry: Element<'a, Message>, path: &std::path::Path) -> Element<'a, Message> {
    mouse_area(entry)
        .on_right_press(Message::MenuOpen(crate::app::MenuOn::Place(
            path.to_path_buf(),
        )))
        .into()
}

const PICKER_WIDTH: f32 = 640.0;
const MENU_WIDTH: f32 = 280.0;
/// The room round a menu's items, and the height a line between them takes.
const MENU_PADDING: f32 = 5.0;
const MENU_LINE: f32 = 9.0;
/// The dialog that asks whether to run a program.
const RUN_WIDTH: f32 = 520.0;
/// The most room what a plugin's program has to say is given.
const OUTPUT_WIDTH: f32 = 820.0;
const OUTPUT_HEIGHT: f32 = 640.0;
/// How far the output keeps from the window's edges.
const OUTPUT_EDGE: f32 = 36.0;
/// How many lines of it are shown at their own height: more are given
/// all the room there is, and scroll.
const OUTPUT_SHORT: usize = 14;
/// How wide the names of the facts are in the properties, and each of the
/// permission switches.
const PROPS_LABEL: f32 = 84.0;
const PROPS_SWITCH: f32 = 118.0;
/// How many names the bulk rename shows at once.
const BULK_ROWS: usize = 12;
const BULK_LABEL_WIDTH: f32 = 76.0;
const TAB_MAX_WIDTH: f32 = 220.0;
/// The size and date columns give way before names get narrower than this.
const MIN_NAME_WIDTH: f32 = 170.0;

/// Which of the optional columns a file list has room for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Columns {
    pub size: bool,
    pub date: bool,
}
/// Gap between the top of the window and the picker.
const PICKER_TOP: f32 = 96.0;
/// The room between the window's edge, or its bars, and a panel that floats
/// in a corner or along a side.
const FLOAT_EDGE: f32 = 14.0;

impl App {
    pub fn view(&self) -> Element<'_, Message> {
        let mut panes = Row::new().height(Length::Fill);
        for (index, pane) in self.config.layout.panes.iter().enumerate() {
            if index > 0 {
                panes = panes.push(self.vertical_line());
            }
            panes = panes.push(match pane {
                Pane::Sidebar => self.sidebar(),
                Pane::Files => self.files_area(),
                Pane::Preview => self.preview(),
            });
        }

        // The header takes the title bar's place, so it comes first.
        let mut window = Column::new()
            .push(self.header_bar())
            .push(self.horizontal_line());
        // The tab bar only takes up room once there is something to switch
        // between.
        if self.tabs.len() > 1 {
            window = window.push(self.tab_bar()).push(self.horizontal_line());
        }
        window = window.push(panes).push(self.horizontal_line());
        if let Some(pick) = &self.pick {
            window = window
                .push(self.pick_bar(pick))
                .push(self.horizontal_line());
        }
        let window = window.push(self.status_bar());

        // Without a title bar a hairline sets the window apart, and the
        // corners are rounded where the desktop leaves that to the window.
        let framed = self.framed();
        let radius = self.window_radius();
        let frame = self.part(&[("window", &[])]);
        let base = container(window)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(if framed { 1.0 } else { 0.0 })
            // Nothing is drawn behind the window's parts: each is filled
            // for itself, so that one can be solid beside another the
            // desktop shows through.
            .style(move |_| container::Style {
                text_color: Some(frame.color),
                border: Border {
                    color: frame.border.color,
                    width: if framed { 1.0 } else { 0.0 },
                    radius: radius.into(),
                },
                ..container::Style::default()
            });

        let mut layers = Stack::new().push(base);
        // Under everything that asks for an answer, and out of the way of
        // the key hints where they share its corner: they are soon gone.
        if (self.key_hints().is_empty() || self.style.hints_at != self.style.jobs_at)
            && let Some(jobs) = self.jobs_panel()
        {
            layers = layers.push(jobs);
        }
        match (&self.picker, &self.prompt) {
            (Some(picker), _) => layers = layers.push(self.picker_overlay(picker)),
            (None, Some(Prompt::BulkRename(bulk))) => {
                layers = layers.push(self.bulk_rename_overlay(bulk));
            }
            (None, Some(Prompt::Run { path, runnable })) => {
                layers = layers.push(self.run_overlay(path, runnable));
            }
            (None, Some(Prompt::Admin { request, .. })) => {
                layers = layers.push(self.question(
                    "Do it as administrator?".to_string(),
                    admin_warning(request),
                    crate::app::describe(request),
                    vec![
                        ("No", "n", Message::AdminAnswer(false)),
                        ("As administrator", "enter", Message::AdminAnswer(true)),
                    ],
                ));
            }
            (
                None,
                Some(Prompt::Clash {
                    sources,
                    dest,
                    clashing,
                    ..
                }),
            ) => {
                layers = layers.push(self.clash_overlay(sources, dest, clashing));
            }
            _ => {}
        }
        if let Some(hints) = self.key_hint_panel() {
            layers = layers.push(hints);
        }
        if let Some(props) = &self.props {
            layers = layers.push(self.props_overlay(props));
        }
        // What a plugin's program has to say steps aside while a question
        // one of its keys asked is being answered.
        if self.picker.is_none()
            && self.prompt.is_none()
            && let Some(errand) = self
                .reading
                .and_then(|id| self.errands.iter().find(|errand| errand.id == id))
        {
            layers = layers.push(self.output_overlay(errand));
        }
        if let Some(menu) = &self.menu {
            layers = layers.push(self.menu_overlay(menu));
        }
        if framed {
            layers = layers.push(self.resize_grips());
        }
        layers.into()
    }

    /// A small panel in the corner listing what can follow the keys pressed
    /// so far. Clicks pass through it.
    fn key_hint_panel(&self) -> Option<Element<'_, Message>> {
        let hints = self.key_hints();
        if hints.is_empty() {
            return None;
        }
        let style = &self.style;
        let key_width = hints
            .iter()
            .map(|(keys, _)| keys.chars().count())
            .max()
            .unwrap_or(1) as f32
            * style.font_size
            * 0.65
            + 10.0;

        // Two columns once the list is long, filled downwards.
        let per_column = if hints.len() > 8 {
            hints.len().div_ceil(2)
        } else {
            hints.len()
        };
        let key = self.part(&[("hints", &[]), ("key", &[])]);
        let what = self.part(&[("hints", &[]), ("title", &[])]);
        let mut columns = Row::new().spacing(28);
        for chunk in hints.chunks(per_column) {
            let mut column = Column::new().spacing(5);
            for (keys, title) in chunk {
                column = column.push(
                    row![
                        self.words(&key, keys.clone()).width(key_width),
                        self.words(&what, title.clone()),
                    ]
                    .align_y(Alignment::Center),
                );
            }
            columns = columns.push(column);
        }
        let heading = self.part(&[("hints", &[]), ("heading", &[])]);
        let heading = self
            .shaped(&heading, self.hint_heading(), -1.0)
            .color(heading.color);

        let look = self.part(&[("hints", &[])]);
        let panel = container(column![heading, columns].spacing(9))
            .padding(Padding::from([12.0, 16.0]))
            .style(move |_| container::Style {
                shadow: iced::Shadow {
                    color: Color {
                        a: 0.35,
                        ..Color::BLACK
                    },
                    offset: iced::Vector::new(0.0, 4.0),
                    blur_radius: 18.0,
                },
                ..panel(&look)
            });
        Some(self.placed(panel.into(), style.hints_at).into())
    }

    /// Puts a panel that floats over the window in one of its nine places,
    /// clear of the header, the tabs and the status bar.
    fn placed<'a>(
        &self,
        panel: Element<'a, Message>,
        place: dhd_config::Place,
    ) -> iced::widget::Container<'a, Message> {
        let style = &self.style;
        let side = |at: i8| match at {
            -1 => Alignment::Start,
            0 => Alignment::Center,
            _ => Alignment::End,
        };
        let tabs = if self.tabs.len() > 1 {
            style.bar_height() + 1.0
        } else {
            0.0
        };
        container(panel)
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(side(place.across()))
            .align_y(side(place.down()))
            .padding(Padding {
                top: style.header_height() + tabs + FLOAT_EDGE,
                right: FLOAT_EDGE,
                bottom: style.bar_height() + FLOAT_EDGE,
                left: FLOAT_EDGE,
            })
    }

    /// What is running, in a panel in the corner: each operation with how
    /// far along it is, how fast it goes, how long it has left, and a
    /// button to stop it. It never takes the keyboard.
    fn jobs_panel(&self) -> Option<Element<'_, Message>> {
        let jobs = self.jobs_on_show();
        let errands = self.errands_on_show();
        if jobs.is_empty() && errands.is_empty() {
            return None;
        }
        let style = &self.style;
        let outer: [Node<'_>; 1] = [("jobs", &[])];
        let look = self.part(&outer);
        let title = self.part(&[outer[0], ("title", &[])]);
        let note = self.part(&[outer[0], ("note", &[])]);
        let track = self.part(&[outer[0], ("bar", &[])]);
        let fill = self.part(&[outer[0], ("bar", &[]), ("done", &[])]);
        // A name too long for the panel is cut short, not wrapped.
        let one_line = |part: &Part, words: String| -> Element<'_, Message> {
            container(self.words(part, words).wrapping(text::Wrapping::None))
                .width(Length::Fill)
                .clip(true)
                .into()
        };

        // The newest are the ones most likely to be watched.
        let older = jobs.len().saturating_sub(JOBS_SHOWN);
        let mut list = Column::new().spacing(14);
        for job in jobs.iter().skip(older) {
            let fraction = job.fraction();
            let stop = self.icon_button(
                Icon::Close,
                self.pressable(&outer, "button", &[]),
                Message::StopJob(job.id),
            );
            let mut item = Column::new().spacing(4).push(
                row![one_line(&title, job.title()), stop]
                    .spacing(8)
                    .align_y(Alignment::Center),
            );
            if let Some(name) = job.control.doing().filter(|_| !job.control.is_cancelled()) {
                item = item.push(one_line(&note, name));
            }
            let percent = fraction.map_or(String::new(), |fraction| {
                format!("{}%", (fraction * 100.0).floor())
            });
            item = item.push(
                row![
                    self.job_bar(fraction, job.phase(), track, fill),
                    self.words(&note, percent)
                        .width(style.font_size * 2.8)
                        .align_x(Alignment::End),
                ]
                .spacing(8)
                .align_y(Alignment::Center),
            );
            let figures = job.figures();
            if !figures.is_empty() {
                item = item.push(one_line(&note, figures));
            }
            list = list.push(item);
        }
        if older > 0 {
            list = list.push(one_line(&note, format!("and {older} more")));
        }
        // What plugins have running: a click on one shows what it has had
        // to say.
        for errand in errands {
            let stop = self.icon_button(
                Icon::Close,
                self.pressable(&outer, "button", &[]),
                Message::StopErrand(errand.id),
            );
            let name = mouse_area(one_line(&title, errand.title.clone()))
                .interaction(mouse::Interaction::Pointer)
                .on_press(Message::ReadErrand(errand.id));
            list = list.push(
                Column::new()
                    .spacing(4)
                    .push(row![name, stop].spacing(8).align_y(Alignment::Center))
                    .push(self.job_bar(None, errand.phase(), track, fill))
                    .push(one_line(&note, errand.state())),
            );
        }
        let keys = self.jobs_keys();
        if !keys.is_empty() {
            list = list.push(one_line(&note, keys));
        }

        let panel = container(list)
            .width(Length::Fill)
            .max_width(JOBS_WIDTH)
            .padding(Padding::from([12.0, 14.0]))
            .style(move |_| container::Style {
                shadow: iced::Shadow {
                    color: Color {
                        a: 0.35,
                        ..Color::BLACK
                    },
                    offset: iced::Vector::new(0.0, 4.0),
                    blur_radius: 18.0,
                },
                ..panel(&look)
            });
        Some(self.placed(opaque(panel), style.jobs_at).into())
    }

    /// A bar filled as far as the operation has got. Where that cannot be
    /// told, a piece of it goes from side to side instead: it is at work,
    /// and that is all there is to say.
    fn job_bar<'a>(
        &self,
        fraction: Option<f32>,
        phase: f32,
        track: Part,
        fill: Part,
    ) -> Element<'a, Message> {
        const WHOLE: u16 = 1000;
        const PIECE: u16 = 220;
        let (before, done, after) = match fraction {
            Some(fraction) => {
                let done = (fraction.clamp(0.0, 1.0) * f32::from(WHOLE)) as u16;
                (0, done, WHOLE - done)
            }
            None => {
                let before = (phase.clamp(0.0, 1.0) * f32::from(WHOLE - PIECE)) as u16;
                (before, PIECE, WHOLE - PIECE - before)
            }
        };
        let gap = |portion: u16| Space::new().width(Length::FillPortion(portion));
        let mut bar = Row::new().height(Length::Fill);
        if before > 0 {
            bar = bar.push(gap(before));
        }
        if done > 0 {
            bar = bar.push(
                container(Space::new())
                    .width(Length::FillPortion(done))
                    .height(Length::Fill)
                    .style(move |_| container::Style {
                        background: fill.fill(),
                        border: fill.border,
                        ..container::Style::default()
                    }),
            );
        }
        if after > 0 {
            bar = bar.push(gap(after));
        }
        container(bar)
            .width(Length::Fill)
            .height(JOB_BAR)
            .clip(true)
            .style(move |_| container::Style {
                background: track.fill(),
                border: track.border,
                ..container::Style::default()
            })
            .into()
    }

    /// Thin strips along the window's edges that resize it, as a title bar's
    /// frame would. Presses anywhere else fall through to what is below.
    fn resize_grips(&self) -> Element<'_, Message> {
        use mouse::Interaction::{
            ResizingDiagonallyDown, ResizingDiagonallyUp, ResizingHorizontally, ResizingVertically,
        };
        use window::Direction;

        let grip = |width: Length, height: Length, direction, interaction| {
            mouse_area(Space::new().width(width).height(height))
                .interaction(interaction)
                .on_press(Message::Window(Frame::Resize(direction)))
        };
        let (edge, corner) = (Length::Fixed(RESIZE_EDGE), Length::Fixed(RESIZE_CORNER));
        column![
            row![
                grip(corner, edge, Direction::NorthWest, ResizingDiagonallyDown),
                grip(Length::Fill, edge, Direction::North, ResizingVertically),
                grip(corner, edge, Direction::NorthEast, ResizingDiagonallyUp),
            ],
            row![
                grip(edge, Length::Fill, Direction::West, ResizingHorizontally),
                Space::new().width(Length::Fill).height(Length::Fill),
                grip(edge, Length::Fill, Direction::East, ResizingHorizontally),
            ]
            .height(Length::Fill),
            row![
                grip(corner, edge, Direction::SouthWest, ResizingDiagonallyUp),
                grip(Length::Fill, edge, Direction::South, ResizingVertically),
                grip(corner, edge, Direction::SouthEast, ResizingDiagonallyDown),
            ],
        ]
        .into()
    }

    // --- Bulk rename --------------------------------------------------------

    /// Two fields and, under them, each name as it is and as it would
    /// become. Floats over the dimmed window like the picker.
    fn bulk_rename_overlay<'a>(&'a self, bulk: &'a BulkRename) -> Element<'a, Message> {
        let style = &self.style;

        let dialog: [Node<'_>; 1] = [("dialog", &[])];
        let inside = |leaf: &'static str, states: &[&str]| self.part(&[dialog[0], (leaf, states)]);
        let label = inside("label", &[]);
        let field = |title: &'a str, hint: &'a str, value: &'a str, id: &'static str| {
            let input = text_input(hint, value)
                .id(id)
                .on_submit(Message::PromptSubmit)
                .size(style.font_size)
                .font(style.font)
                .padding(Padding::from([4.0, 8.0]))
                .width(Length::Fill);
            let input = if id == BULK_FIND_ID {
                input.on_input(Message::BulkFind)
            } else {
                input.on_input(Message::BulkReplace)
            };
            row![
                container(self.words(&label, title)).width(BULK_LABEL_WIDTH),
                input
            ]
            .align_y(Alignment::Center)
        };
        let fields = column![
            field(
                "Find",
                "a pattern (regular expression), or empty to rename whole names",
                &bulk.find,
                BULK_FIND_ID
            ),
            field(
                "Replace",
                "new text; {n} counts, {n:03} pads, {name} is the old name",
                &bulk.replace,
                BULK_REPLACE_ID
            ),
        ]
        .spacing(6)
        .padding(SIDE_PADDING);

        let note = |content: String, wrong: bool| {
            let look = inside("note", when(wrong, &["problem"]));
            container(self.words(&look, content))
                .height(style.row_height)
                .padding(Padding::from([0.0, SIDE_PADDING]))
                .align_y(Alignment::Center)
        };

        let old = inside("old", &[]);
        let mut rows = Column::new();
        let summary = match &bulk.plan {
            Err(error) => note(format!("Find: {error}"), true),
            Ok(plan) => {
                for item in plan.iter().take(BULK_ROWS) {
                    let (new_text, new) = match &item.problem {
                        Some(problem) => (
                            format!("{}  ({})", item.new, problem.describe()),
                            inside("new", &["problem"]),
                        ),
                        None if item.changes() => (item.new.clone(), inside("new", &[])),
                        None => ("unchanged".to_string(), inside("new", &["unchanged"])),
                    };
                    let line = row![
                        container(self.words(&old, item.old.as_str()))
                            .width(Length::FillPortion(1))
                            .clip(true),
                        self.words(&old, "→"),
                        container(self.words(&new, new_text))
                            .width(Length::FillPortion(1))
                            .clip(true),
                    ]
                    .spacing(SIDE_PADDING)
                    .align_y(Alignment::Center);
                    rows = rows.push(
                        container(line)
                            .height(style.row_height)
                            .padding(Padding::from([0.0, SIDE_PADDING]))
                            .align_y(Alignment::Center),
                    );
                }
                if plan.len() > BULK_ROWS {
                    rows = rows.push(note(
                        format!("… and {} more", plan.len() - BULK_ROWS),
                        false,
                    ));
                }
                let (changing, problems) = bulk.counts();
                let mut summary = format!("{changing} of {} will be renamed", plan.len());
                if problems > 0 {
                    summary.push_str(&format!(", {problems} cannot be"));
                }
                summary.push_str("  ·  enter to rename, tab to switch field, esc to cancel");
                note(summary, problems > 0)
            }
        };

        let look = self.part(&dialog);
        let panel = container(column![
            fields,
            self.horizontal_line(),
            rows,
            self.horizontal_line(),
            summary
        ])
        .width(PICKER_WIDTH)
        .clip(true)
        .style(move |_| panel(&look));

        let backdrop = container(opaque(panel))
            .center_x(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top: PICKER_TOP,
                ..Padding::ZERO
            })
            .style({
                // The dimming keeps to the window's rounded shape.
                let radius = self.window_radius();
                move |_| container::Style {
                    background: Some(Background::Color(Color {
                        a: 0.45,
                        ..Color::BLACK
                    })),
                    border: Border {
                        radius: radius.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }
            });
        opaque(backdrop)
    }

    /// Asks, over the dimmed window, whether to run the program that was
    /// opened.
    fn run_overlay<'a>(
        &'a self,
        path: &'a std::path::Path,
        runnable: &'a dhd_core::run::Runnable,
    ) -> Element<'a, Message> {
        use crate::app::RunAs;
        use dhd_core::run::Kind;

        let name = crate::app::bookmark_name(path);
        let place = format::tilde(path, crate::app::home_dir().as_deref());
        let (heading, about, detail) = match (&runnable.kind, runnable.allowed) {
            (Kind::Launcher { name, exec, .. }, _) => (
                format!("Start {name}?"),
                "This is a launcher. It starts a program, which can then do anything you can:",
                exec.clone(),
            ),
            (Kind::Script, _) => (
                format!("Run {name}?"),
                "This is a script. Running it lets it do anything you can.",
                place,
            ),
            (Kind::Program, true) => (
                format!("Run {name}?"),
                "This is a program. Running it lets it do anything you can.",
                place,
            ),
            (Kind::Program, false) => (
                format!("Run {name}?"),
                "This is a program, but it is not yet marked as one that may run, as a \
                 fresh download is not. Running it marks it.",
                place,
            ),
        };
        let mut answers = vec![("No", "n", Message::RunAnswer(None))];
        if runnable.kind == Kind::Script {
            answers.push(("Open as text", "o", Message::RunAnswer(Some(RunAs::File))));
        }
        answers.push((
            "In a terminal",
            "t",
            Message::RunAnswer(Some(RunAs::InTerminal)),
        ));
        answers.push(("Run", "enter", Message::RunAnswer(Some(RunAs::Itself))));
        self.question(heading, about.to_string(), detail, answers)
    }

    /// Asks what becomes of pasted things whose names are taken where they
    /// are going.
    fn clash_overlay<'a>(
        &'a self,
        sources: &'a [std::path::PathBuf],
        dest: &'a std::path::Path,
        clashing: &'a [std::path::PathBuf],
    ) -> Element<'a, Message> {
        use dhd_core::ops::Clash;

        let folder = crate::app::bookmark_name(dest);
        let names: Vec<String> = clashing
            .iter()
            .map(|path| crate::app::bookmark_name(path))
            .collect();
        let heading = match names.as_slice() {
            [one] if sources.len() == 1 => format!("{one} is already in {folder}"),
            _ => format!(
                "{} of {} are already in {folder}",
                names.len(),
                format::count(sources.len(), "item")
            ),
        };
        const SHOWN: usize = 4;
        let mut detail = names
            .iter()
            .take(SHOWN)
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        if names.len() > SHOWN {
            detail.push_str(&format!(" and {} more", names.len() - SHOWN));
        }
        let about = "Replacing puts what is there now in the trash. A folder is merged \
                     into the one that is there: only files inside that clash are replaced.";
        self.question(
            heading,
            about.to_string(),
            detail,
            vec![
                ("Cancel", "n", Message::ClashAnswer(None)),
                ("Skip", "s", Message::ClashAnswer(Some(Clash::Skip))),
                ("Replace", "r", Message::ClashAnswer(Some(Clash::Replace))),
                (
                    "Keep both",
                    "enter",
                    Message::ClashAnswer(Some(Clash::KeepBoth)),
                ),
            ],
        )
    }

    /// A menu over the window, its corner where the mouse was, moved in
    /// from the edges so that all of it shows. A click anywhere else puts
    /// it away, and nothing underneath reacts while it is up.
    fn menu_overlay<'a>(&'a self, menu: &'a crate::app::Menu) -> Element<'a, Message> {
        use crate::app::MenuItem;

        let style = &self.style;
        let root: [Node<'_>; 1] = [("menu", &[])];
        let look = self.part(&root);
        let line = self.part(&[("separator", &[])]);

        let mut height = 2.0 * MENU_PADDING;
        let mut rows = Column::new().width(Length::Fill);
        for (index, item) in menu.items.iter().enumerate() {
            let MenuItem::Do { title, keys, what } = item else {
                height += MENU_LINE;
                rows = rows.push(
                    container(container(Space::new().width(Length::Fill).height(1)).style(
                        move |_| container::Style {
                            background: line.fill().or(Some(Background::Color(line.color))),
                            ..container::Style::default()
                        },
                    ))
                    .height(MENU_LINE)
                    .padding(Padding::from([0.0, 6.0]))
                    .align_y(Alignment::Center),
                );
                continue;
            };
            height += style.row_height;
            let danger = matches!(
                what,
                crate::app::MenuDo::Action(
                    dhd_config::Action::Delete | dhd_config::Action::EmptyTrash
                )
            );
            let (idle, hover) = match (index == menu.cursor, danger) {
                (true, true) => self.pressable(&root, "item", &["active", "danger"]),
                (true, false) => self.pressable(&root, "item", &["active"]),
                (false, true) => self.pressable(&root, "item", &["danger"]),
                (false, false) => self.pressable(&root, "item", &[]),
            };
            let key_look = self.part(&[root[0], ("item", &[]), ("key", &[])]);
            rows = rows.push(
                button(
                    row![
                        self.shaped(&idle, title.as_str(), 0.0),
                        Space::new().width(Length::Fill),
                        self.shaped(&key_look, keys.as_str(), -1.0)
                            .color(key_look.color),
                    ]
                    .spacing(16)
                    .height(Length::Fill)
                    .align_y(Alignment::Center),
                )
                .width(Length::Fill)
                .height(style.row_height)
                .padding(Padding::from([0.0, 10.0]))
                .on_press(Message::MenuPick(index))
                .style(move |_, status| {
                    let look = match status {
                        button::Status::Hovered | button::Status::Pressed => hover,
                        _ => idle,
                    };
                    button::Style {
                        background: look.fill(),
                        text_color: look.color,
                        border: look.border,
                        ..button::Style::default()
                    }
                }),
            );
        }
        let panel = container(rows)
            .width(MENU_WIDTH)
            .padding(MENU_PADDING)
            .style(move |_| panel(&look));

        const EDGE: f32 = 8.0;
        let room = |size: f32, window: f32| (window - size - EDGE).max(EDGE);
        let placed = match menu.at {
            Some(at) => container(opaque(panel)).padding(Padding {
                left: at.x.clamp(EDGE, room(MENU_WIDTH, self.window_width)),
                top: at.y.clamp(EDGE, room(height, self.window_height)),
                ..Padding::ZERO
            }),
            None => container(opaque(panel)).center(Length::Fill),
        }
        .width(Length::Fill)
        .height(Length::Fill);
        opaque(
            mouse_area(placed)
                .on_press(Message::MenuClose)
                .on_right_press(Message::MenuClose),
        )
    }

    /// A question over the dimmed window: what is asked, what it means,
    /// what it is about, and a button for each answer that names its key.
    /// The first answer is the way out, which a click outside gives too;
    /// the last is the one enter gives, and is drawn as such.
    fn question<'a>(
        &'a self,
        heading: String,
        about: String,
        detail: String,
        answers: Vec<(&'static str, &'static str, Message)>,
    ) -> Element<'a, Message> {
        let dialog: [Node<'_>; 1] = [("dialog", &[])];
        let look = self.part(&dialog);
        let title = self.part(&[dialog[0], ("title", &[])]);
        let note = self.part(&[dialog[0], ("note", &[])]);

        let way_out = answers
            .first()
            .map(|(_, _, message)| message.clone())
            .expect("a question has answers");
        let last = answers.len() - 1;
        let mut buttons = Row::new().spacing(8).align_y(Alignment::Center);
        for (index, (label, key, message)) in answers.into_iter().enumerate() {
            let states = when(index == last, &["primary"]);
            let (idle, hover) = self.pressable(&dialog, "button", states);
            let key_look = self.part(&[dialog[0], ("button", states), ("key", &[])]);
            buttons = buttons.push(
                button(
                    row![
                        self.shaped(&idle, label, 0.0),
                        self.shaped(&key_look, key, -1.0).color(key_look.color),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([6.0, 14.0]))
                .on_press(message)
                .style(move |_, status| {
                    let look = match status {
                        button::Status::Hovered | button::Status::Pressed => hover,
                        _ => idle,
                    };
                    button::Style {
                        background: look.fill(),
                        text_color: look.color,
                        border: look.border,
                        ..button::Style::default()
                    }
                }),
            );
        }

        let panel = container(
            column![
                self.shaped(&title, heading, 3.0).color(title.color),
                self.words(&look, about).wrapping(text::Wrapping::Word),
                container(self.words(&note, detail)).clip(true),
                Space::new().height(6),
                answer_lines(buttons),
            ]
            .spacing(10),
        )
        .width(RUN_WIDTH)
        .padding(Padding::from([18.0, 20.0]))
        .style(move |_| panel(&look));

        let backdrop = container(opaque(panel)).center(Length::Fill).style({
            // The dimming keeps to the window's rounded shape.
            let radius = self.window_radius();
            move |_| container::Style {
                background: Some(Background::Color(Color {
                    a: 0.45,
                    ..Color::BLACK
                })),
                border: Border {
                    radius: radius.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }
        });
        opaque(mouse_area(backdrop).on_press(way_out))
    }

    /// What a program a plugin left running has had to say, over the
    /// dimmed window, with the keys it answers to under it.
    fn output_overlay<'a>(&'a self, errand: &'a Errand) -> Element<'a, Message> {
        let dialog: [Node<'_>; 1] = [("dialog", &[])];
        let look = self.part(&dialog);
        let title = self.part(&[dialog[0], ("title", &[])]);
        let note = self.part(&[dialog[0], ("note", &[])]);
        let problem = self.part(&[dialog[0], ("note", &["problem"])]);

        let state = if matches!(errand.how, errand::How::Failed(_)) {
            &problem
        } else {
            &note
        };
        let heading = row![
            self.shaped(&title, errand.title.as_str(), 3.0)
                .color(title.color),
            Space::new().width(Length::Fill),
            self.words(state, errand.state()),
        ]
        .spacing(12)
        .align_y(Alignment::Center);

        let said: Element<'a, Message> = if errand.text.trim().is_empty() {
            let waiting = if errand.running() {
                "Nothing yet…"
            } else {
                "It had nothing to say"
            };
            self.words(&note, waiting).into()
        } else {
            self.words(&look, errand.text.as_str())
                .wrapping(text::Wrapping::WordOrGlyph)
                .width(Length::Fill)
                .into()
        };
        // A few lines are as tall as they are. More take the room there
        // is, and scroll.
        let lines: usize = errand
            .text
            .lines()
            .map(|line| 1 + line.chars().count() / 80)
            .sum();
        let said = scrollable(container(said).padding(Padding {
            right: SCROLLBAR_GUTTER + 6.0,
            ..Padding::ZERO
        }))
        .id(errand::OUTPUT_ID)
        .width(Length::Fill)
        .height(if lines > OUTPUT_SHORT {
            Length::Fill
        } else {
            Length::Shrink
        })
        .on_scroll(|viewport| {
            let end = viewport.content_bounds().height - viewport.bounds().height;
            Message::OutputScrolled(viewport.absolute_offset().y >= end - 1.0)
        });

        // The plugin's own keys first, then what every output answers to.
        let mut answers: Vec<(String, String, Message, bool)> = errand
            .keys
            .iter()
            .map(|key| {
                (
                    key.title.clone(),
                    key.chord.to_string(),
                    Message::OutputKey(key.index),
                    false,
                )
            })
            .collect();
        if errand.running() {
            answers.push((
                "Stop".to_string(),
                "ctrl+c".to_string(),
                Message::StopErrand(errand.id),
                false,
            ));
        }
        answers.push((
            "Copy".to_string(),
            "y".to_string(),
            Message::OutputCopy,
            false,
        ));
        answers.push((
            "Close".to_string(),
            "esc".to_string(),
            Message::OutputClose,
            true,
        ));
        let mut buttons = Row::new().spacing(8).align_y(Alignment::Center);
        for (label, key, message, primary) in answers {
            let states = when(primary, &["primary"]);
            let (idle, hover) = self.pressable(&dialog, "button", states);
            let key_look = self.part(&[dialog[0], ("button", states), ("key", &[])]);
            buttons = buttons.push(
                button(
                    row![
                        self.shaped(&idle, label, 0.0),
                        self.shaped(&key_look, key, -1.0).color(key_look.color),
                    ]
                    .spacing(8)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([6.0, 14.0]))
                .on_press(message)
                .style(move |_, status| {
                    let look = match status {
                        button::Status::Hovered | button::Status::Pressed => hover,
                        _ => idle,
                    };
                    button::Style {
                        background: look.fill(),
                        text_color: look.color,
                        border: look.border,
                        ..button::Style::default()
                    }
                }),
            );
        }

        let panel = container(column![heading, said, answer_lines(buttons)].spacing(14))
            .width(Length::Fill)
            .max_width(OUTPUT_WIDTH)
            .max_height(OUTPUT_HEIGHT)
            .padding(Padding::from([18.0, 20.0]))
            .style(move |_| panel(&look));
        let backdrop = container(opaque(panel))
            .center(Length::Fill)
            .padding(OUTPUT_EDGE)
            .style({
                let radius = self.window_radius();
                move |_| container::Style {
                    background: Some(Background::Color(Color {
                        a: 0.45,
                        ..Color::BLACK
                    })),
                    border: Border {
                        radius: radius.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }
            });
        opaque(mouse_area(backdrop).on_press(Message::OutputClose))
    }

    /// What there is to know about a file or folder, or several, with
    /// switches for who may do what with one.
    fn props_overlay<'a>(&'a self, props: &'a crate::app::Props) -> Element<'a, Message> {
        use crate::app::Holds;
        use dhd_core::props::Kind;

        let dialog: [Node<'_>; 1] = [("dialog", &[])];
        let look = self.part(&dialog);
        let title = self.part(&[dialog[0], ("title", &[])]);
        let note = self.part(&[dialog[0], ("note", &[])]);
        let problem = self.part(&[dialog[0], ("note", &["problem"])]);
        let home = crate::app::home_dir();
        let place = |path: &std::path::Path| format::tilde(path, home.as_deref());

        let heading = match props.paths.as_slice() {
            [one] => crate::app::bookmark_name(one),
            several => format::count(several.len(), "item"),
        };
        let holds = match props.holds {
            Holds::Measuring => "Adding up…".to_string(),
            Holds::Unknown => "Not known".to_string(),
            Holds::Known(tally) => {
                let mut text = format::size(tally.bytes);
                if tally.folders > 0 || tally.files > 1 {
                    text.push_str(&format!(
                        " in {}",
                        format::count(tally.files as usize, "file")
                    ));
                    // The folder itself is not one of those inside it.
                    let inside = tally.folders - u64::from(props.facts.is_some());
                    if inside > 0 {
                        text.push_str(&format!(
                            " and {}",
                            format::count(inside as usize, "folder")
                        ));
                    }
                }
                if tally.unread > 0 {
                    text.push_str(&format!(
                        ", not counting {} that could not be read",
                        format::count(tally.unread as usize, "folder")
                    ));
                }
                text
            }
        };

        let mut known: Vec<(&'static str, String)> = Vec::new();
        let mut fact = |label: &'static str, value: String| known.push((label, value));
        match &props.facts {
            Some(facts) => {
                fact(
                    "Kind",
                    match (facts.kind, facts.is_dir, facts.broken) {
                        (Kind::File, ..) => "File",
                        (Kind::Folder, ..) => "Folder",
                        (Kind::Link, _, true) => "Link to something that is not there",
                        (Kind::Link, true, _) => "Link to a folder",
                        (Kind::Link, false, _) => "Link to a file",
                        (Kind::Other, ..) => "Not a file: a device, a socket or a pipe",
                    }
                    .to_string(),
                );
                if let Some(target) = &facts.target {
                    fact("Leads to", place(target));
                }
                if let Some(parent) = facts.path.parent() {
                    fact("In", place(parent));
                }
                fact(if facts.is_dir { "Holds" } else { "Size" }, holds);
                fact("Modified", format::date(facts.modified));
                fact("Opened", format::date(facts.accessed));
                if facts.created.is_some() {
                    fact("Created", format::date(facts.created));
                }
                fact("Owner", format!("{}, group {}", facts.owner, facts.group));
                fact(
                    "May",
                    format!(
                        "{}  ({:o})",
                        &format::permissions(facts.mode, false, false)[1..],
                        facts.mode
                    ),
                );
            }
            None => {
                if let Some(parent) = props.paths.first().and_then(|path| path.parent()) {
                    fact("In", place(parent));
                }
                fact("Hold", holds);
            }
        }

        let mut lines = Column::new().spacing(7);
        for (label, value) in known {
            lines = lines.push(
                row![
                    container(self.words(&note, label)).width(PROPS_LABEL),
                    self.words(&look, value)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(12),
            );
        }
        let mut inside = Column::new()
            .spacing(14)
            .push(self.shaped(&title, heading, 3.0).color(title.color))
            .push(lines);

        if let Some(facts) = &props.facts {
            // Who, down the side; what they may do, along the top.
            let cell = |content: Element<'a, Message>| container(content).width(PROPS_SWITCH);
            let mut grid = Column::new().spacing(6);
            for (row_index, who) in ["Owner", "Group", "Others"].into_iter().enumerate() {
                let mut switches = Row::new()
                    .spacing(6)
                    .align_y(Alignment::Center)
                    .push(container(self.words(&note, who)).width(PROPS_LABEL + 6.0));
                let words = if facts.is_dir {
                    ["List", "Change", "Enter"]
                } else {
                    ["Read", "Write", "Run"]
                };
                for (column_index, word) in words.into_iter().enumerate() {
                    let bit = row_index * 3 + column_index;
                    let on = facts.mode & (0o400 >> bit) != 0;
                    let states: Vec<&str> = [(on, "on"), (props.cursor == bit, "focused")]
                        .into_iter()
                        .filter_map(|(is, state)| is.then_some(state))
                        .collect();
                    let (idle, hover) = self.pressable(&dialog, "switch", &states);
                    let label = if on {
                        word.to_string()
                    } else {
                        format!("No {}", word.to_lowercase())
                    };
                    switches = switches.push(cell(
                        button(container(self.shaped(&idle, label, 0.0)).center_x(Length::Fill))
                            .width(Length::Fill)
                            .padding(Padding::from([5.0, 4.0]))
                            .on_press(Message::PropsToggle(bit))
                            .style(move |_, status| {
                                let look = match status {
                                    button::Status::Hovered | button::Status::Pressed => hover,
                                    _ => idle,
                                };
                                button::Style {
                                    background: look.fill(),
                                    text_color: look.color,
                                    border: look.border,
                                    ..button::Style::default()
                                }
                            })
                            .into(),
                    ));
                }
                grid = grid.push(switches);
            }
            inside = inside.push(grid);
        }
        if let Some(complaint) = &props.complaint {
            inside = inside.push(
                self.words(&problem, complaint.as_str())
                    .wrapping(text::Wrapping::WordOrGlyph),
            );
        }

        let (idle, hover) = self.pressable(&dialog, "button", &["primary"]);
        let key_look = self.part(&[dialog[0], ("button", &["primary"]), ("key", &[])]);
        let close = button(
            row![
                self.shaped(&idle, "Close", 0.0),
                self.shaped(&key_look, "esc", -1.0).color(key_look.color),
            ]
            .spacing(8)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([6.0, 14.0]))
        .on_press(Message::PropsClose)
        .style(move |_, status| {
            let look = match status {
                button::Status::Hovered | button::Status::Pressed => hover,
                _ => idle,
            };
            button::Style {
                background: look.fill(),
                text_color: look.color,
                border: look.border,
                ..button::Style::default()
            }
        });
        let hint = if props.facts.is_some() {
            "h j k l move over the switches, space changes one"
        } else {
            ""
        };
        inside = inside.push(
            row![
                self.shaped(&note, hint, -1.0).color(note.color),
                Space::new().width(Length::Fill),
                close,
            ]
            .align_y(Alignment::Center),
        );

        let panel = container(inside)
            .width(RUN_WIDTH)
            .padding(Padding::from([18.0, 20.0]))
            .style(move |_| panel(&look));
        let backdrop = container(opaque(panel)).center(Length::Fill).style({
            let radius = self.window_radius();
            move |_| container::Style {
                background: Some(Background::Color(Color {
                    a: 0.45,
                    ..Color::BLACK
                })),
                border: Border {
                    radius: radius.into(),
                    ..Border::default()
                },
                ..container::Style::default()
            }
        });
        opaque(mouse_area(backdrop).on_press(Message::PropsClose))
    }

    // --- Picker -------------------------------------------------------------

    /// The picker floats over the dimmed window. Clicking outside it closes
    /// it, and nothing underneath reacts while it is open.
    fn picker_overlay<'a>(&'a self, picker: &'a Picker) -> Element<'a, Message> {
        let style = &self.style;

        let input = text_input(picker.placeholder(), &picker.input)
            .id(picker::INPUT_ID)
            .on_input(Message::PickerInput)
            .on_submit(Message::PickerSubmit)
            .size(style.font_size + 1.0)
            .font(style.font)
            .padding(Padding::from([8.0, SIDE_PADDING]))
            .width(Length::Fill);

        let note = self.part(&[("picker", &[]), ("note", &[])]);
        let note = |content: String| {
            container(self.words(&note, content))
                .height(style.row_height)
                .padding(Padding::from([0.0, SIDE_PADDING]))
                .align_y(Alignment::Center)
        };

        let mut rows = Column::new();
        if picker.matches.is_empty() {
            rows = rows.push(note(picker.empty_text().to_string()));
        }
        let on_screen = picker
            .matches
            .iter()
            .enumerate()
            .skip(picker.first)
            .take(picker::ROWS);
        for (position, found) in on_screen {
            rows = rows.push(self.picker_row(
                position,
                &picker.items[found.index],
                found,
                position == picker.selected,
            ));
        }
        if !picker.items.is_empty() {
            let mut summary = format!("{} of {}", picker.matches.len(), picker.items.len());
            if picker.truncated {
                summary.push_str(" (large folder: only the nearest levels were scanned)");
            }
            rows = rows.push(self.horizontal_line());
            rows = rows.push(note(summary));
        }

        let look = self.part(&[("picker", &[])]);
        let panel = container(column![input, rows])
            .width(PICKER_WIDTH)
            .clip(true)
            .style(move |_| panel(&look));

        // What is placed is the room the picker takes with a full list, and
        // the picker hangs from the top of that: where it is typed into
        // stays put as the list under it grows and shrinks.
        let at = style.picker_at;
        let full = (style.font_size + 1.0) * 1.3
            + 16.0
            + (picker::ROWS + 1) as f32 * style.row_height
            + 1.0;
        let top = match at.down() {
            -1 => PICKER_TOP,
            0 => ((self.window_height - full) / 2.0).max(FLOAT_EDGE),
            _ => (self.window_height - full - style.bar_height() - FLOAT_EDGE).max(FLOAT_EDGE),
        };
        let backdrop = container(opaque(panel))
            .width(Length::Fill)
            .height(Length::Fill)
            .align_x(match at.across() {
                -1 => Alignment::Start,
                0 => Alignment::Center,
                _ => Alignment::End,
            })
            .padding(Padding {
                top,
                right: FLOAT_EDGE,
                bottom: 0.0,
                left: FLOAT_EDGE,
            })
            .style({
                // The dimming keeps to the window's rounded shape.
                let radius = self.window_radius();
                move |_| container::Style {
                    background: Some(Background::Color(Color {
                        a: 0.45,
                        ..Color::BLACK
                    })),
                    border: Border {
                        radius: radius.into(),
                        ..Border::default()
                    },
                    ..container::Style::default()
                }
            });

        opaque(mouse_area(backdrop).on_press(Message::PickerClose))
    }

    fn picker_row<'a>(
        &'a self,
        position: usize,
        item: &'a picker::Item,
        found: &fuzzy::Match,
        selected: bool,
    ) -> Element<'a, Message> {
        let style = &self.style;
        let hovered = self.hover == Some(Hover::Pick(position));
        let mut states: Vec<&str> = Vec::new();
        if selected {
            states.push("selected");
        }
        if hovered {
            states.push("hover");
        }
        let row: [Node<'_>; 2] = [("picker", &[]), ("row", &states)];
        let look = self.part(&row);
        let found_look = self.part(&[row[0], row[1], ("match", &[])]);
        let detail = self.part(&[row[0], row[1], ("detail", &[])]);

        // Draw the letters the query matched on the search colour.
        let mut spans: Vec<text::Span<'a, (), iced::Font>> = Vec::new();
        let mut cursor = 0;
        for range in fuzzy::highlight_ranges(&item.label, &found.positions) {
            spans.push(span(&item.label[cursor..range.start]));
            spans.push(marked_span(&item.label[range.clone()], &found_look));
            cursor = range.end;
        }
        spans.push(span(&item.label[cursor..]));

        let label = rich_text(spans)
            .size(look.sized(0.0))
            .font(look.font)
            .color(look.color)
            .wrapping(text::Wrapping::None);

        let line = row![
            container(label).width(Length::Fill).clip(true),
            self.words(&detail, item.detail.as_str()),
        ]
        .spacing(SIDE_PADDING)
        .align_y(Alignment::Center);

        let pill = container(line)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding::from([0.0, SIDE_PADDING - PILL_INSET]))
            .align_y(Alignment::Center)
            .clip(true)
            .style(move |_| container::Style {
                background: look.fill(),
                border: look.border,
                ..container::Style::default()
            });
        let cell = container(pill)
            .width(Length::Fill)
            .height(style.row_height)
            .padding(Padding::from([1.0, PILL_INSET]));

        mouse_area(cell)
            .on_press(Message::PickerChoose(position))
            .on_move(move |_| Message::Hovered(Hover::Pick(position)))
            .on_exit(Message::Unhovered(Hover::Pick(position)))
            .into()
    }

    // --- Building blocks ----------------------------------------------------

    /// Width of the size column: room for "1023.9 KiB" at the current font
    /// size, monospace included.
    fn size_column(&self) -> f32 {
        self.style.font_size * 6.5
    }

    /// Width of the date column: room for "2026-12-07 23:18".
    fn date_column(&self) -> f32 {
        self.style.font_size * 10.5
    }

    /// The file list at this distance from the window's left edge, if one
    /// is: worked out from the window and the configured layout, as
    /// [`Self::list_width`] is.
    pub(crate) fn pane_at(&self, x: f32) -> Option<crate::browser::BrowserId> {
        let layout = &self.config.layout;
        let side = |pane: &Pane| match pane {
            Pane::Sidebar => layout.sidebar_width + 1.0,
            Pane::Preview => layout.preview_width + 1.0,
            Pane::Files => 0.0,
        };
        let before: f32 = layout
            .panes
            .iter()
            .take_while(|pane| **pane != Pane::Files)
            .map(side)
            .sum();
        let width = self.window_width - layout.panes.iter().map(side).sum::<f32>();
        let within = x - before;
        if width <= 0.0 || within < 0.0 || within >= width {
            return None;
        }
        // Side by side, the lists share the room equally.
        let panes = &self.tab().panes;
        if !self.tab().is_split() && layout.mode == Mode::Miller {
            // The parent's column is beside the list, not part of it.
            let parent = layout.parent_width + 1.0;
            return (within >= parent).then(|| self.tab().browser().id);
        }
        let index = ((within / width) * panes.len() as f32) as usize;
        panes.get(index.min(panes.len() - 1)).map(|pane| pane.id)
    }

    /// How far from the window's left edge a file list begins, worked out
    /// as [`Self::pane_at`] works out which list is where.
    pub(crate) fn pane_left(&self, id: crate::browser::BrowserId) -> Option<f32> {
        let layout = &self.config.layout;
        let side = |pane: &Pane| match pane {
            Pane::Sidebar => layout.sidebar_width + 1.0,
            Pane::Preview => layout.preview_width + 1.0,
            Pane::Files => 0.0,
        };
        let before: f32 = layout
            .panes
            .iter()
            .take_while(|pane| **pane != Pane::Files)
            .map(side)
            .sum();
        let width = self.window_width - layout.panes.iter().map(side).sum::<f32>();
        let panes = &self.tab().panes;
        if !self.tab().is_split() && layout.mode == Mode::Miller {
            return (self.tab().browser().id == id).then_some(before + layout.parent_width + 1.0);
        }
        let index = panes.iter().position(|pane| pane.id == id)?;
        Some(before + width / panes.len() as f32 * index as f32)
    }

    /// The shape of the grid a list is drawn as, when it is drawn as one.
    pub(crate) fn grid(&self, browser: &Browser) -> Option<Grid> {
        if self.view_for(&browser.cwd) != dhd_config::View::Grid {
            return None;
        }
        let icon = self.grid_icon as f32;
        let room = (self.list_width() - 2.0 * PILL_INSET - SCROLLBAR_GUTTER).max(1.0);
        // Room for the picture, and for a name to be told from the next.
        let least = (icon + 4.0 * CELL_TOP).max(self.style.font_size * 7.0);
        let columns = ((room / least) as usize).max(1);
        Some(Grid {
            columns,
            cell_width: room / columns as f32,
            cell_height: CELL_TOP
                + icon
                + CELL_GAP
                + CELL_LINES * self.name_line()
                + CELL_BOTTOM
                + 2.0 * CELL_SPACE,
            icon,
        })
    }

    /// The height of a line of a name under its picture.
    fn name_line(&self) -> f32 {
        (self.style.font_size * 1.3).ceil()
    }

    /// The thing in a list at this place in the window, if one is there:
    /// the row of a list, the cell of a grid.
    pub(crate) fn entry_at(&self, pane: &Browser, at: Point) -> Option<usize> {
        let top = self.list_top();
        if at.y < top || at.y >= top + self.viewport_height(pane) {
            return None;
        }
        let down = at.y - top + pane.scroll_y;
        let index = match self.grid(pane) {
            None => (down / self.style.row_height) as usize,
            Some(grid) => {
                let across = at.x - self.pane_left(pane.id)? - PILL_INSET;
                let column = (across / grid.cell_width) as usize;
                if across < 0.0 || column >= grid.columns {
                    return None;
                }
                (down / grid.cell_height) as usize * grid.columns + column
            }
        };
        (index < pane.entries.len()).then_some(index)
    }

    /// The folder each line of the sidebar stands for, from the top as
    /// [`Self::sidebar`] draws them: nothing for a heading, or for a drive
    /// that is not mounted.
    pub(crate) fn sidebar_lines(&self) -> Vec<Option<PathBuf>> {
        let mut lines: Vec<Option<PathBuf>> = Vec::new();
        lines.extend(self.places.iter().map(|place| Some(place.path.clone())));
        if !self.bookmarks.is_empty() {
            lines.push(None);
        }
        lines.extend(self.bookmarks.iter().map(|mark| Some(mark.path.clone())));
        for (_, places) in &self.place_groups {
            lines.push(None);
            lines.extend(places.iter().map(|place| Some(place.path.clone())));
        }
        if !self.devices.is_empty() {
            lines.push(None);
        }
        lines.extend(self.devices.iter().map(|volume| {
            volume
                .mount_point
                .clone()
                .or_else(|| self.shown_as(volume).map(|remote| remote.path.clone()))
        }));
        let network = self.network();
        if !network.is_empty() {
            lines.push(None);
        }
        lines.extend(network.iter().map(|remote| Some(remote.path.clone())));
        lines
    }

    /// Where a line of the sidebar is in the window: how far from the left
    /// the sidebar begins, and how far down its `index`th line does.
    pub(crate) fn sidebar_line_at(&self, index: usize) -> Option<Point> {
        let layout = &self.config.layout;
        let side = |pane: &Pane| match pane {
            Pane::Sidebar => layout.sidebar_width + 1.0,
            Pane::Preview => layout.preview_width + 1.0,
            Pane::Files => 0.0,
        };
        let files = (self.window_width - layout.panes.iter().map(side).sum::<f32>()).max(0.0);
        let mut left = 0.0;
        for pane in &layout.panes {
            match pane {
                Pane::Sidebar => {
                    let pitch = self.style.row_height + SIDEBAR_GAP;
                    let top = self.body_top() + PILL_INSET + index as f32 * pitch;
                    return Some(Point::new(left, top));
                }
                Pane::Files => left += files,
                Pane::Preview => left += layout.preview_width + 1.0,
            }
        }
        None
    }

    /// The folder of the sidebar's line at this place in the window, if
    /// one is there: a place, a bookmark, a mounted drive or a server.
    pub(crate) fn place_at(&self, at: Point) -> Option<PathBuf> {
        let first = self.sidebar_line_at(0)?;
        let across = at.x - first.x;
        let down = at.y - first.y;
        if across < 0.0 || across >= self.config.layout.sidebar_width || down < 0.0 {
            return None;
        }
        let pitch = self.style.row_height + SIDEBAR_GAP;
        let index = (down / pitch) as usize;
        // Between two lines is on neither.
        if down - index as f32 * pitch >= self.style.row_height {
            return None;
        }
        self.sidebar_lines().into_iter().nth(index).flatten()
    }

    /// The width of one file list, worked out from the window and the
    /// configured layout.
    pub(crate) fn list_width(&self) -> f32 {
        let layout = &self.config.layout;
        let mut width = self.window_width;
        for pane in &layout.panes {
            match pane {
                Pane::Sidebar => width -= layout.sidebar_width + 1.0,
                Pane::Preview => width -= layout.preview_width + 1.0,
                Pane::Files => {}
            }
        }
        if self.tab().is_split() {
            (width - 1.0) / 2.0
        } else if layout.mode == Mode::Miller {
            width - layout.parent_width - 1.0
        } else {
            width
        }
    }

    /// Narrow lists drop the date column, then the size column, so that
    /// names stay readable.
    pub(crate) fn columns(&self) -> Columns {
        let padding = self.list_padding();
        let for_names = self.list_width() - padding.left - padding.right;
        let with_size = for_names - self.size_column() - SIDE_PADDING;
        let with_date = with_size - self.date_column() - SIDE_PADDING;
        Columns {
            size: with_size >= MIN_NAME_WIDTH,
            date: with_date >= MIN_NAME_WIDTH,
        }
    }

    /// The number beside the entry at `index` of a list, where the lists
    /// are numbered: how far it is from the cursor, or its place counted
    /// from one. The entry under the cursor has its place either way, as
    /// in vim with both of its settings on: that is the number for `G`.
    pub(crate) fn row_number(&self, browser: &Browser, index: usize) -> Option<usize> {
        use dhd_config::Numbers;
        match self.config.layout.numbers {
            Numbers::Off => None,
            Numbers::Relative if index != browser.cursor => Some(index.abs_diff(browser.cursor)),
            Numbers::Relative | Numbers::Absolute => Some(index + 1),
        }
    }

    /// How wide the numbers beside the entries of a list are, when there
    /// are any: room for the place of the last entry, and for two digits
    /// at the least so that a short list does not shift as it grows.
    fn number_column(&self, browser: &Browser) -> Option<f32> {
        if self.config.layout.numbers == dhd_config::Numbers::Off {
            return None;
        }
        let digits = browser.entries.len().max(10).to_string().len();
        Some(self.style.font_size * 0.62 * digits as f32)
    }

    fn list_padding(&self) -> Padding {
        Padding {
            top: 0.0,
            bottom: 0.0,
            left: SIDE_PADDING,
            right: SIDE_PADDING + SCROLLBAR_GUTTER,
        }
    }

    /// The look of a part of the window: each part on the way in, with the
    /// states it is in. See [`crate::style::Style::part`].
    fn part(&self, path: &[Node<'_>]) -> Part {
        self.style.part(path)
    }

    /// A part as it is, and as it is with the pointer over it: for buttons,
    /// which know of the pointer only as they are drawn.
    fn pressable(&self, outer: &[Node<'_>], leaf: &str, states: &[&str]) -> (Part, Part) {
        let mut hovered: Vec<&str> = states.to_vec();
        hovered.push("hover");
        let mut path: Vec<Node<'_>> = outer.to_vec();
        path.push((leaf, states));
        let idle = self.part(&path);
        path.pop();
        path.push((leaf, &hovered));
        (idle, self.part(&path))
    }

    /// Text in a part's font and size, taking its colour from what it is
    /// in. `offset` is how much larger than the text around it it is drawn
    /// unless a rule sizes it.
    fn shaped<'a>(
        &self,
        part: &Part,
        content: impl text::IntoFragment<'a>,
        offset: f32,
    ) -> Text<'a> {
        text(content)
            .size(part.sized(offset))
            .font(part.font)
            .wrapping(text::Wrapping::None)
    }

    /// Text as a part has it: colour, font and size.
    fn words<'a>(&self, part: &Part, content: impl text::IntoFragment<'a>) -> Text<'a> {
        self.shaped(part, content, 0.0).color(part.color)
    }

    fn horizontal_line(&self) -> Element<'_, Message> {
        let look = self.part(&[("separator", &[])]);
        container(Space::new())
            .width(Length::Fill)
            .height(1)
            .style(move |_| container::Style {
                background: look.fill(),
                ..container::Style::default()
            })
            .into()
    }

    fn vertical_line(&self) -> Element<'_, Message> {
        let look = self.part(&[("separator", &[])]);
        container(Space::new())
            .width(1)
            .height(Length::Fill)
            .style(move |_| container::Style {
                background: look.fill(),
                ..container::Style::default()
            })
            .into()
    }

    /// A full-width strip, as the part given has it, with vertically
    /// centred content.
    fn bar<'a>(
        &self,
        look: Part,
        content: impl Into<Element<'a, Message>>,
    ) -> Element<'a, Message> {
        self.bar_rounded(look, content, border::Radius::default())
    }

    /// A bar at an edge of the window, which shares its rounded corners.
    fn bar_rounded<'a>(
        &self,
        look: Part,
        content: impl Into<Element<'a, Message>>,
        radius: border::Radius,
    ) -> Element<'a, Message> {
        container(content)
            .width(Length::Fill)
            .height(self.style.bar_height())
            .padding(Padding::from([0.0, SIDE_PADDING]))
            .align_y(Alignment::Center)
            .clip(true)
            .style(move |_| container::Style {
                background: look.fill(),
                text_color: Some(look.color),
                border: Border {
                    radius,
                    ..look.border
                },
                ..container::Style::default()
            })
            .into()
    }

    /// The radius of the window's corners as seen from inside its hairline.
    fn inner_radius(&self) -> f32 {
        (self.window_radius() - 1.0).max(0.0)
    }

    fn icon_size(&self) -> f32 {
        (self.style.font_size * 1.15).round()
    }

    /// One of the small drawings, in a colour of the theme.
    fn icon<'a>(&self, icon: Icon, color: Color) -> Element<'a, Message> {
        let size = self.icon_size();
        svg(icon.handle())
            .width(size)
            .height(size)
            .style(move |_, _| svg::Style { color: Some(color) })
            .into()
    }

    /// An icon from the desktop's theme, in its own colours.
    fn shown<'a>(&self, shown: crate::icons::Shown) -> Element<'a, Message> {
        let size = self.icon_size();
        match shown {
            crate::icons::Shown::Drawing(handle) => svg(handle).width(size).height(size).into(),
            crate::icons::Shown::Picture(handle) => {
                iced::widget::image(handle).width(size).height(size).into()
            }
        }
    }

    /// The icon for a place or a drive: the desktop's where the config asks
    /// for those and the theme has one, else DHD's own in `color`.
    fn place_icon<'a>(&self, icon: Icon, color: Color) -> Element<'a, Message> {
        let size = self.icon_size() as u32;
        match self
            .desktop_icons
            .as_ref()
            .and_then(|desktop| desktop.place(icon, size))
        {
            Some(shown) => self.shown(shown),
            None => self.icon(icon, color),
        }
    }

    /// The icon for an entry of a file list, chosen the same way.
    fn entry_icon<'a>(&self, entry: &Entry, color: Color) -> Element<'a, Message> {
        let size = self.icon_size() as u32;
        let themed = self.desktop_icons.as_ref().and_then(|desktop| {
            if entry.is_dir {
                desktop.folder(size)
            } else {
                desktop.file(&entry.name, size)
            }
        });
        match (themed, entry.is_dir) {
            (Some(shown), _) => self.shown(shown),
            (None, true) => self.icon(Icon::Folder, color),
            (None, false) => self.icon(Icon::for_file(&entry.name), color),
        }
    }

    /// A square button holding an icon. `looks` is how it is drawn, and how
    /// with the pointer over it.
    fn icon_button<'a>(
        &self,
        icon: Icon,
        (idle, hover): (Part, Part),
        on_press: Message,
    ) -> Element<'a, Message> {
        let size = self.style.row_height;
        button(container(self.icon(icon, idle.color)).center(Length::Fill))
            .width(size)
            .height(size)
            .padding(0)
            .on_press(on_press)
            .style(move |_, status| {
                let look = match status {
                    button::Status::Hovered | button::Status::Pressed => hover,
                    _ => idle,
                };
                button::Style {
                    background: look.fill(),
                    border: look.border,
                    ..button::Style::default()
                }
            })
            .into()
    }

    // --- Bars ---------------------------------------------------------------

    /// The header: back, forward and up, the path as steps to click, and the
    /// window's buttons. With no title bar it is also what the window is
    /// dragged by.
    fn header_bar(&self) -> Element<'_, Message> {
        let style = &self.style;
        let header: [Node<'_>; 1] = [("header", &[])];
        let plain = self.pressable(&header, "button", &[]);
        let nav = row![
            self.icon_button(Icon::Back, plain, Message::Run(Action::Back)),
            self.icon_button(Icon::Forward, plain, Message::Run(Action::Forward)),
            self.icon_button(Icon::Up, plain, Message::Run(Action::ParentDir)),
        ]
        .spacing(2);
        let mut line = row![
            nav,
            container(self.breadcrumbs()).width(Length::Fill).clip(true)
        ]
        .spacing(10)
        .align_y(Alignment::Center);

        let (sizing, close) = self.window_buttons();
        let mut buttons = Row::new().spacing(2);
        if sizing {
            buttons = buttons
                .push(self.icon_button(Icon::Minimize, plain, Message::Window(Frame::Minimize)))
                .push(self.icon_button(
                    Icon::Maximize,
                    plain,
                    Message::Window(Frame::ToggleMaximize),
                ));
        }
        if close {
            buttons = buttons.push(self.icon_button(
                Icon::Close,
                self.pressable(&header, "close", &[]),
                Message::Window(Frame::Close),
            ));
        }
        line = line.push(buttons);

        let (look, radius) = (self.part(&header), self.inner_radius());
        let bar = container(line)
            .width(Length::Fill)
            .height(style.header_height())
            .padding(Padding::from([0.0, 8.0]))
            .align_y(Alignment::Center)
            .style(move |_| container::Style {
                background: look.fill(),
                text_color: Some(look.color),
                border: Border {
                    radius: border::Radius {
                        top_left: radius,
                        top_right: radius,
                        ..border::Radius::default()
                    },
                    ..look.border
                },
                ..container::Style::default()
            });
        if self.own_frame() {
            mouse_area(bar)
                .on_press(Message::Window(Frame::Drag))
                .on_double_click(Message::Window(Frame::ToggleMaximize))
                .into()
        } else {
            bar.into()
        }
    }

    /// The current folder as a row of steps, each a click away. The home
    /// folder stands for everything above it, and the nearest steps are the
    /// ones kept when the window is too narrow for all of them.
    fn breadcrumbs(&self) -> Element<'_, Message> {
        let style = &self.style;
        let cwd = &self.browser().cwd;
        let home = crate::app::home_dir();

        let trash = self.trash_home();
        let mut steps: Vec<(String, std::path::PathBuf)> = Vec::new();
        let mut path = std::path::PathBuf::new();
        for component in cwd.components() {
            path.push(component);
            if home.as_deref() == Some(path.as_path()) {
                steps.clear();
                steps.push(("Home".to_string(), path.clone()));
            } else if path == trash {
                // The trash is a place of its own, wherever it is kept.
                steps.clear();
                steps.push(("Trash".to_string(), path.clone()));
            } else if self.is_recent(&path) {
                // And so are the files opened lately.
                steps.clear();
                steps.push(("Recent".to_string(), path.clone()));
            } else {
                let name = match component {
                    std::path::Component::RootDir => "/".to_string(),
                    other => other.as_os_str().to_string_lossy().into_owned(),
                };
                steps.push((name, path.clone()));
            }
        }

        // Roughly what fits beside the buttons, in characters.
        let room = ((self.window_width - 280.0) / (style.font_size * 0.62)).max(12.0) as usize;
        let length = |steps: &[(String, std::path::PathBuf)]| -> usize {
            steps.iter().map(|(name, _)| name.chars().count() + 3).sum()
        };
        let mut shortened = false;
        while steps.len() > 1 && length(&steps) > room {
            steps.remove(0);
            shortened = true;
        }

        let trail: [Node<'_>; 2] = [("header", &[]), ("path", &[])];
        let between = self.part(&trail);
        let mut line = Row::new().align_y(Alignment::Center);
        if shortened {
            line = line.push(self.words(&between, "…"));
        }
        let last = steps.len().saturating_sub(1);
        let mut after_root = false;
        for (index, (name, path)) in steps.into_iter().enumerate() {
            // The root is itself a slash, so none follows it.
            if (index > 0 || shortened) && !after_root {
                line = line.push(self.words(&between, "/"));
            }
            after_root = name == "/";
            let (idle, hover) = self.pressable(&trail, "step", when(index == last, &["current"]));
            line = line.push(
                button(self.shaped(&idle, name, 0.0))
                    .padding(Padding::from([3.0, 7.0]))
                    .on_press(Message::GoTo(path))
                    .style(move |_, status| {
                        let look = match status {
                            button::Status::Hovered | button::Status::Pressed => hover,
                            _ => idle,
                        };
                        button::Style {
                            background: look.fill(),
                            text_color: look.color,
                            border: look.border,
                            ..button::Style::default()
                        }
                    }),
            );
        }
        line.into()
    }

    /// Shown while choosing for another program: what is being asked for,
    /// the file type on show, and the two ways out.
    fn pick_bar<'a>(&'a self, pick: &'a Pick) -> Element<'a, Message> {
        let bar: [Node<'_>; 1] = [("pick", &[])];
        let inside = |leaf: &'static str| self.part(&[bar[0], (leaf, &[])]);
        let mut line = row![self.words(&inside("title"), pick.title())]
            .spacing(12)
            .align_y(Alignment::Center);
        if pick.kind == pick::Kind::Save && !pick.name.is_empty() {
            line = line.push(self.words(&inside("name"), pick.name.as_str()));
        }
        if let Some(filter) = pick.active_filter() {
            let title = if pick.filters.len() > 1 {
                format!(
                    "{} ({} of {})",
                    filter.name,
                    pick.filter + 1,
                    pick.filters.len()
                )
            } else {
                filter.name.clone()
            };
            line = line.push(self.bar_button(title, false, Message::Run(Action::NextFilter)));
        }
        line = line
            .push(Space::new().width(Length::Fill))
            .push(self.words(&inside("note"), self.pick_hint()))
            .push(self.bar_button("Cancel", false, Message::Run(Action::Quit)))
            .push(self.bar_button(pick.accept(), true, Message::Run(Action::Choose)));
        self.bar(self.part(&bar), line)
    }

    fn bar_button<'a>(
        &self,
        title: impl text::IntoFragment<'a>,
        primary: bool,
        on_press: Message,
    ) -> Element<'a, Message> {
        let (idle, hover) = self.pressable(&[("pick", &[])], "button", when(primary, &["primary"]));
        button(self.shaped(&idle, title, 0.0))
            .padding(Padding::from([1.0, 12.0]))
            .on_press(on_press)
            .style(move |_, status| {
                let look = match status {
                    button::Status::Hovered | button::Status::Pressed => hover,
                    _ => idle,
                };
                button::Style {
                    background: look.fill(),
                    text_color: look.color,
                    border: look.border,
                    ..button::Style::default()
                }
            })
            .into()
    }

    /// One label per tab, named after the folder its focused pane shows.
    /// Click to switch, middle-click to close.
    fn tab_bar(&self) -> Element<'_, Message> {
        let style = &self.style;
        let bar: [Node<'_>; 1] = [("tabs", &[])];
        let mut tabs = Row::new()
            .height(Length::Fill)
            .spacing(2)
            .padding(Padding::from([4.0, PILL_INSET]));

        for (index, tab) in self.tabs.iter().enumerate() {
            let active = index == self.active;
            let mut title = tab.browser().title();
            // Not the name of the folder that stands for them.
            if self.is_recent(&tab.browser().cwd) {
                title = "Recent".to_string();
            }
            if tab.is_split() {
                title.push_str(" ⫽");
            }
            let look = self.part(&[bar[0], ("tab", when(active, &["active"]))]);
            let label = container(self.words(&look, title))
                .height(Length::Fill)
                .max_width(TAB_MAX_WIDTH)
                .padding(Padding::from([0.0, SIDE_PADDING]))
                .align_y(Alignment::Center)
                .clip(true)
                .style(move |_| container::Style {
                    background: look.fill(),
                    border: look.border,
                    ..container::Style::default()
                });
            let cell = container(label).height(Length::Fill);

            tabs = tabs.push(
                mouse_area(cell)
                    .on_press(Message::TabPressed(index))
                    .on_middle_press(Message::TabClosed(index)),
            );
        }

        let look = self.part(&bar);
        container(tabs)
            .width(Length::Fill)
            .height(style.bar_height())
            .clip(true)
            .style(move |_| container::Style {
                background: look.fill(),
                border: look.border,
                ..container::Style::default()
            })
            .into()
    }

    fn status_bar(&self) -> Element<'_, Message> {
        let bar: [Node<'_>; 1] = [("status", &[])];
        let inside = |leaf: &'static str, states: &[&str]| self.part(&[bar[0], (leaf, states)]);
        let (asking, warning) = (inside("prompt", &[]), inside("prompt", &["danger"]));

        let left: Element<'_, Message> = match &self.prompt {
            Some(Prompt::Rename { input, .. }) => self.text_prompt("Rename to:", input),
            Some(Prompt::NewDir { input }) => self.text_prompt("New folder:", input),
            Some(Prompt::NewFile { input }) => self.text_prompt("New file:", input),
            Some(Prompt::Plugin { title, input, .. }) => self.text_prompt(title, input),
            Some(Prompt::Compress { input, .. }) => self.text_prompt("Compress to:", input),
            Some(Prompt::Connect { input }) => self.text_prompt("Connect to:", input),
            Some(Prompt::GoTo { input }) => self.text_prompt("Go to:", input),
            Some(Prompt::MarkPattern { input }) => self.text_prompt("Mark names like:", input),
            Some(Prompt::Checksum { input, .. }) => {
                self.text_prompt("SHA-256 to check against (none: work it out):", input)
            }
            Some(Prompt::FindInFiles { input }) => self.text_prompt("Find in files:", input),
            Some(Prompt::ExtractTo { input, .. }) => self.text_prompt("Extract to:", input),
            Some(Prompt::SaveAs { input }) => self.text_prompt("Save as:", input),
            Some(Prompt::ConfirmOverwrite { path }) => self
                .words(
                    &warning,
                    format!(
                        "{} is already here. Replace it? (y/n)",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                )
                .into(),
            Some(Prompt::Search { input, .. }) => self.text_prompt("Search:", input),
            Some(Prompt::Filter { input }) => self.text_prompt("Show only names with:", input),
            Some(Prompt::NameBookmark { input, .. }) => {
                self.text_prompt("Call the bookmark:", input)
            }
            Some(Prompt::BulkRename(bulk)) => self
                .words(
                    &asking,
                    format!("Renaming {}", format::count(bulk.paths.len(), "item")),
                )
                .into(),
            Some(Prompt::Letter { jump }) => self
                .words(
                    &asking,
                    if *jump {
                        "Go to which letter?"
                    } else {
                        "Which letter for this folder? Its own letter again takes it away."
                    },
                )
                .into(),
            // Asked in a dialog over the window, where it cannot be missed.
            Some(Prompt::Run { path, .. }) => self
                .words(&asking, format!("Run {}?", crate::app::bookmark_name(path)))
                .into(),
            Some(Prompt::Admin { .. }) => self.words(&asking, "Do it as administrator?").into(),
            // Asked in a dialog over the window too.
            Some(Prompt::Clash { clashing, .. }) => self
                .words(
                    &asking,
                    format!("{} already there", format::count(clashing.len(), "item")),
                )
                .into(),
            Some(Prompt::ConfirmPurge { paths, everything }) => self
                .words(
                    &warning,
                    if *everything {
                        format!(
                            "Empty the trash? {} will be gone for good. (y/n)",
                            format::count(paths.len(), "item")
                        )
                    } else {
                        format!(
                            "Delete {} from the trash for good? This cannot be undone. (y/n)",
                            format::count(paths.len(), "item")
                        )
                    },
                )
                .into(),
            Some(Prompt::ConfirmDelete { paths }) => self
                .words(
                    &warning,
                    format!(
                        "Permanently delete {}? This cannot be undone. (y/n)",
                        format::count(paths.len(), "item")
                    ),
                )
                .into(),
            None => match self.job_status() {
                // An error stays up even while something is running.
                Some(progress) if !self.status.is_error => {
                    self.words(&inside("progress", &[]), progress).into()
                }
                _ => self
                    .words(&self.status_message(), self.status.text.as_str())
                    .into(),
            },
        };

        let browser = self.browser();
        // What plugins have to say comes first, in the order of its names.
        let mut facts: Vec<String> = self.segments.values().cloned().collect();
        // In the trash, where what the cursor is on came from, and when.
        if self.in_trash()
            && let Some(binned) = browser.current().and_then(|entry| self.binned(&entry.path))
        {
            let was_in = binned.from.parent().unwrap_or(&binned.from);
            facts.push(format!(
                "was in {}",
                format::tilde(was_in, crate::app::home_dir().as_deref())
            ));
            if binned.when.is_some() {
                facts.push(format!("trashed {}", format::date(binned.when)));
            }
        }
        // Among the files opened lately, where the one under the cursor is:
        // two of a name are told apart by it.
        if self.in_recent()
            && let Some(entry) = browser.current()
        {
            let folder = entry.path.parent().unwrap_or(&entry.path);
            facts.push(format!(
                "in {}",
                format::tilde(folder, crate::app::home_dir().as_deref())
            ));
        }
        facts.push(format::count(browser.entries.len(), "item"));
        if !browser.marked.is_empty() {
            // With the size of the marked files; folders count for nothing,
            // their contents not having been added up.
            let bytes: u64 = browser
                .entries
                .iter()
                .filter(|entry| !entry.is_dir && browser.marked.contains(&entry.path))
                .map(|entry| entry.size)
                .sum();
            facts.push(if bytes > 0 {
                format!("{} marked ({})", browser.marked.len(), format::size(bytes))
            } else {
                format!("{} marked", browser.marked.len())
            });
        }
        if let Some(yank) = &self.yanked {
            facts.push(format!(
                "{} {}",
                yank.paths.len(),
                if yank.cut {
                    "cut"
                } else if self.vim_words() {
                    "yanked"
                } else {
                    "copied"
                }
            ));
        }
        if browser.within.is_some() {
            facts.push("in an archive".to_string());
        }
        if self.show_hidden {
            facts.push("hidden shown".to_string());
        }
        if let Some(free) = self.free_space.get(&browser.cwd) {
            facts.push(format!("{} free", format::size(*free)));
        }
        if let Some(query) = self.active_query() {
            facts.push(format!("/{query}"));
        }
        if let Some(filter) = &browser.filter {
            facts.push(format!("only \u{201c}{}\u{201d}", filter.trim()));
        }
        let mut right = Row::new().spacing(SIDE_PADDING).align_y(Alignment::Center);
        if !self.pending.is_empty() || self.count.is_some() {
            right = right.push(self.words(&inside("keys", &[]), self.pending_keys()));
        }
        right = right.push(self.words(&inside("facts", &[]), facts.join(" · ")));

        // The last bar: its lower corners are the window's.
        let radius = self.inner_radius();
        self.bar_rounded(
            self.part(&bar),
            row![container(left).width(Length::Fill).clip(true), right]
                .spacing(SIDE_PADDING)
                .align_y(Alignment::Center),
            border::Radius {
                bottom_left: radius,
                bottom_right: radius,
                ..border::Radius::default()
            },
        )
    }

    /// How what the status bar has to say is drawn: plainly, or as an
    /// error.
    fn status_message(&self) -> Part {
        self.part(&[
            ("status", &[]),
            ("message", when(self.status.is_error, &["error"])),
        ])
    }

    fn text_prompt<'a>(&'a self, title: &'a str, value: &'a str) -> Element<'a, Message> {
        // What is wrong with the text, or what Tab found, shows beside it.
        let note = self.words(&self.status_message(), self.status.text.as_str());
        let asking = self.part(&[("status", &[]), ("prompt", &[])]);
        row![
            self.words(&asking, title),
            text_input("", value)
                .id(PROMPT_ID)
                .on_input(Message::PromptInput)
                .on_submit(Message::PromptSubmit)
                .size(self.style.font_size)
                .font(self.style.font)
                .padding(Padding::from([2.0, 6.0]))
                .width(Length::Fill),
            note,
        ]
        .spacing(8)
        .align_y(Alignment::Center)
        .into()
    }

    // --- Sidebar ------------------------------------------------------------

    /// One clickable line of the sidebar: an icon and a name on a rounded
    /// highlight.
    fn sidebar_entry<'a>(
        &'a self,
        icon: Icon,
        name: &'a str,
        active: bool,
        dimmed: bool,
        folder: Option<&Path>,
        on_press: Message,
    ) -> iced::widget::Button<'a, Message> {
        let style = &self.style;
        let mut states: Vec<&str> = Vec::new();
        if active {
            states.push("active");
        }
        if dimmed {
            states.push("dimmed");
        }
        // The place that files being dragged would go into.
        if folder.is_some() && self.drop_place.as_deref() == folder {
            states.push("drop");
        }
        let sidebar: [Node<'_>; 1] = [("sidebar", &[])];
        let (idle, hover) = self.pressable(&sidebar, "row", &states);
        let picture = self.part(&[sidebar[0], ("row", &states), ("icon", &[])]);
        button(
            row![
                self.place_icon(icon, picture.color),
                container(self.shaped(&idle, name, 0.0)).clip(true)
            ]
            .spacing(ICON_GAP)
            .height(Length::Fill)
            .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .height(style.row_height)
        .padding(Padding::from([0.0, SIDE_PADDING - PILL_INSET]))
        .on_press(on_press)
        .style(move |_, status| {
            let look = match status {
                button::Status::Hovered | button::Status::Pressed => hover,
                _ => idle,
            };
            button::Style {
                background: look.fill(),
                text_color: look.color,
                border: look.border,
                ..button::Style::default()
            }
        })
    }

    /// The small title over a group of sidebar entries.
    fn sidebar_heading<'a>(&'a self, title: &'a str) -> Element<'a, Message> {
        let style = &self.style;
        let look = self.part(&[("sidebar", &[]), ("heading", &[])]);
        container(self.shaped(&look, title, -2.0).color(look.color))
            .height(style.row_height)
            .padding(Padding {
                left: SIDE_PADDING - PILL_INSET,
                bottom: 4.0,
                ..Padding::ZERO
            })
            .align_y(Alignment::End)
            .into()
    }

    fn eject_button(&self, on_press: Message) -> Element<'_, Message> {
        self.icon_button(
            Icon::Eject,
            self.pressable(&[("sidebar", &[])], "button", &[]),
            on_press,
        )
    }

    fn sidebar(&self) -> Element<'_, Message> {
        let cwd = &self.browser().cwd;
        let mut entries = Column::new()
            .spacing(SIDEBAR_GAP)
            .padding(Padding::from([PILL_INSET, PILL_INSET]));

        for place in &self.places {
            entries = entries.push(with_menu(
                self.sidebar_entry(
                    Icon::for_place(&place.name),
                    &place.name,
                    place.path == *cwd,
                    false,
                    Some(&place.path),
                    Message::GoTo(place.path.clone()),
                )
                .into(),
                &place.path,
            ));
        }

        if !self.bookmarks.is_empty() {
            entries = entries.push(self.sidebar_heading("Bookmarks"));
        }
        for mark in &self.bookmarks {
            entries = entries.push(with_menu(
                self.sidebar_entry(
                    Icon::Folder,
                    &mark.name,
                    mark.path == *cwd,
                    false,
                    Some(&mark.path),
                    Message::GoTo(mark.path.clone()),
                )
                .into(),
                &mark.path,
            ));
        }

        for (group, places) in &self.place_groups {
            entries = entries.push(self.sidebar_heading(group));
            for place in places {
                entries = entries.push(with_menu(
                    self.sidebar_entry(
                        Icon::Folder,
                        &place.name,
                        place.path == *cwd,
                        false,
                        Some(&place.path),
                        Message::GoTo(place.path.clone()),
                    )
                    .into(),
                    &place.path,
                ));
            }
        }

        // Drives: the mounted ones in full colour with a button to eject,
        // the rest dimmed until a click mounts them.
        if !self.devices.is_empty() {
            entries = entries.push(self.sidebar_heading("Drives"));
        }
        for volume in &self.devices {
            // A phone that is open is where the desktop shows it.
            let shown = self.shown_as(volume);
            let folder = volume
                .mount_point
                .as_deref()
                .or(shown.map(|remote| remote.path.as_path()));
            let mounted = folder.is_some();
            let active = folder.is_some_and(|folder| cwd.starts_with(folder));
            let entry = self.sidebar_entry(
                if dhd_core::portable::is_portable(volume) {
                    Icon::Phone
                } else {
                    Icon::Drive
                },
                &volume.name,
                active,
                !mounted,
                folder,
                Message::VolumePressed(volume.device.clone()),
            );
            let mut line = row![entry].align_y(Alignment::Center);
            if volume.ejectable() {
                line = line.push(self.eject_button(Message::VolumeEject(volume.device.clone())));
            }
            // As for a server: only what DHD can let go of gets the button.
            if let Some(remote) = shown
                && remote.via == dhd_core::remote::Via::Gvfs
            {
                line = line.push(self.eject_button(Message::RemoteEject(remote.path.clone())));
            }
            entries = entries.push(mouse_area(line).on_right_press(Message::MenuOpen(
                crate::app::MenuOn::Volume(volume.device.clone()),
            )));
        }

        let network = self.network();
        if !network.is_empty() {
            entries = entries.push(self.sidebar_heading("Network"));
        }
        for remote in network {
            let entry = self.sidebar_entry(
                Icon::Network,
                &remote.name,
                cwd.starts_with(&remote.path),
                false,
                Some(&remote.path),
                Message::GoTo(remote.path.clone()),
            );
            let mut line = row![entry].align_y(Alignment::Center);
            // Only mounts DHD can take down get the button.
            if remote.via == dhd_core::remote::Via::Gvfs {
                line = line.push(self.eject_button(Message::RemoteEject(remote.path.clone())));
            }
            entries = entries.push(mouse_area(line).on_right_press(Message::MenuOpen(
                crate::app::MenuOn::Remote(remote.path.clone()),
            )));
        }

        self.side_pane("sidebar", entries.into(), self.config.layout.sidebar_width)
    }

    /// A pane beside the files: the sidebar, the parent column, the preview.
    fn side_pane<'a>(
        &self,
        part: &'static str,
        content: Element<'a, Message>,
        width: f32,
    ) -> Element<'a, Message> {
        let look = self.part(&[(part, &[])]);
        container(content)
            .width(width)
            .height(Length::Fill)
            .clip(true)
            .style(move |_| panel(&look))
            .into()
    }

    // --- File lists ---------------------------------------------------------

    /// The files pane: one list, two side by side when the tab is split, or
    /// one with its parent folder beside it in the Miller layout.
    fn files_area(&self) -> Element<'_, Message> {
        let tab = self.tab();

        if tab.is_split() {
            let mut lists = Row::new().width(Length::Fill).height(Length::Fill);
            for (index, browser) in tab.panes.iter().enumerate() {
                if index > 0 {
                    lists = lists.push(self.vertical_line());
                }
                lists = lists.push(self.file_list(browser, index == tab.focus, true));
            }
            return lists.into();
        }

        let list = self.file_list(tab.browser(), true, false);
        if self.config.layout.mode == Mode::Miller {
            row![
                self.parent_column(tab.browser()),
                self.vertical_line(),
                list
            ]
            .width(Length::Fill)
            .height(Length::Fill)
            .into()
        } else {
            list
        }
    }

    /// One file list with its column header. `focused` lists have the
    /// keyboard; `titled` lists show their own path, for split tabs.
    fn file_list<'a>(
        &'a self,
        browser: &'a Browser,
        focused: bool,
        titled: bool,
    ) -> Element<'a, Message> {
        let style = &self.style;

        let columns = self.columns();
        // The titles are a size smaller, and "Name" stands over the names,
        // past their icons.
        // The column sorted by carries an arrow, and a click on a title
        // sorts by it.
        let (sorted_by, reversed) = self.sort_for(&browser.cwd);
        // Among the files opened lately the date is of the opening.
        let dated = if self.is_recent(&browser.cwd) {
            "Opened"
        } else {
            "Modified"
        };
        let files: [Node<'_>; 1] = [("files", &[])];
        let title = |name: &'static str, sort: dhd_config::Sort| {
            let sorted = sorted_by == sort;
            let text = match (sorted, reversed) {
                (false, _) => name.to_string(),
                (true, false) => format!("{name} ↑"),
                (true, true) => format!("{name} ↓"),
            };
            let look = self.part(&[files[0], ("heading", when(sorted, &["sorted"]))]);
            self.shaped(&look, text, -1.0).color(look.color)
        };
        let click = |content: Element<'a, Message>, sort| {
            mouse_area(content)
                .interaction(mouse::Interaction::Pointer)
                .on_press(Message::SortBy(sort))
        };
        let grid = self.grid(browser);
        // And past the numbers, where the entries have them.
        let numbers = self
            .number_column(browser)
            .map_or(0.0, |width| width + ICON_GAP);
        let mut titles = row![click(
            container(title("Name", dhd_config::Sort::Name))
                .padding(Padding {
                    left: numbers + self.icon_size() + ICON_GAP,
                    ..Padding::ZERO
                })
                .width(Length::Fill)
                .into(),
            dhd_config::Sort::Name
        )]
        .spacing(SIDE_PADDING)
        .align_y(Alignment::Center);
        // A grid has no columns to head: the titles are only what it can
        // be sorted by, side by side.
        if grid.is_some() {
            titles = row![
                click(
                    title("Name", dhd_config::Sort::Name).into(),
                    dhd_config::Sort::Name
                ),
                click(
                    title("Size", dhd_config::Sort::Size).into(),
                    dhd_config::Sort::Size
                ),
                click(
                    title(dated, dhd_config::Sort::Modified).into(),
                    dhd_config::Sort::Modified
                ),
            ]
            .spacing(SIDE_PADDING * 1.5)
            .align_y(Alignment::Center);
        }
        let columns = match grid {
            Some(_) => Columns {
                size: false,
                date: false,
            },
            None => columns,
        };
        if columns.size {
            titles = titles.push(click(
                title("Size", dhd_config::Sort::Size)
                    .width(self.size_column())
                    .align_x(Alignment::End)
                    .into(),
                dhd_config::Sort::Size,
            ));
        }
        if columns.date {
            titles = titles.push(click(
                title(dated, dhd_config::Sort::Modified)
                    .width(self.date_column())
                    .into(),
                dhd_config::Sort::Modified,
            ));
        }
        let header = container(titles)
            .height(style.row_height)
            .padding(self.list_padding())
            .align_y(Alignment::Center);

        let body: Element<'_, Message> = if browser.entries.is_empty() {
            let note = self.part(&[files[0], ("note", &[])]);
            let said = match browser.filter {
                Some(_) => "No name here fits",
                None => "Empty folder",
            };
            container(self.words(&note, said))
                .center(Length::Fill)
                .into()
        } else {
            let id = browser.id;
            let rows = match grid {
                Some(grid) => self.visible_cells(browser, focused, grid),
                None => self.visible_rows(browser, focused),
            };
            scrollable(rows)
                .id(browser.scroll_id())
                .on_scroll(move |viewport| Message::Scrolled {
                    browser: id,
                    y: viewport.absolute_offset().y,
                    height: viewport.bounds().height,
                })
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
        };
        // A right click under the rows, or in an empty folder, asks for
        // the folder's menu.
        let body = mouse_area(body)
            .on_right_press(Message::MenuOpen(crate::app::MenuOn::Folder(browser.id)));

        // The title is filled for itself, above the list and not over it.
        let mut list = Column::new().width(Length::Fill).height(Length::Fill);
        if titled {
            let home = crate::app::home_dir();
            let look = self.part(&[files[0], ("title", when(focused, &["focused"]))]);
            list = list.push(
                container(self.words(&look, format::tilde(&browser.cwd, home.as_deref())))
                    .width(Length::Fill)
                    .height(style.row_height)
                    .padding(self.list_padding())
                    .align_y(Alignment::Center)
                    .clip(true)
                    .style(move |_| container::Style {
                        background: look.fill(),
                        border: look.border,
                        ..container::Style::default()
                    }),
            );
        }
        // Where files being dragged would land says so.
        let look = self.part(&[(
            "files",
            when(self.drop_over == Some((browser.id, None)), &["drop"]),
        )]);
        list.push(
            container(Column::new().push(header).push(body))
                .width(Length::Fill)
                .height(Length::Fill)
                .style(move |_| panel(&look)),
        )
        .into()
    }

    /// Only the rows near the visible part of the list are built; spacers
    /// stand in for the rest so the scrollbar still reflects the whole
    /// directory.
    fn visible_rows<'a>(&'a self, browser: &'a Browser, focused: bool) -> Column<'a, Message> {
        let row_height = self.style.row_height;
        let total = browser.entries.len();

        let first = ((browser.scroll_y / row_height) as usize).saturating_sub(OVERSCAN);
        let first = first.min(total);
        let visible = (self.viewport_height(browser) / row_height).ceil() as usize + 2 * OVERSCAN;
        let last = (first + visible).min(total);

        let mut rows = Column::new().width(Length::Fill);
        rows = rows.push(Space::new().height(first as f32 * row_height));
        for (index, entry) in browser.entries[first..last].iter().enumerate() {
            rows = rows.push(self.file_row(browser, focused, first + index, entry));
        }
        rows.push(Space::new().height((total - last) as f32 * row_height))
    }

    /// As [`Self::visible_rows`], for a grid: only the rows of cells near
    /// what is in sight are built.
    fn visible_cells<'a>(
        &'a self,
        browser: &'a Browser,
        focused: bool,
        grid: Grid,
    ) -> Column<'a, Message> {
        let rows = browser.entries.len().div_ceil(grid.columns);
        let first = ((browser.scroll_y / grid.cell_height) as usize)
            .saturating_sub(1)
            .min(rows);
        let visible = (self.viewport_height(browser) / grid.cell_height).ceil() as usize + 2;
        let last = (first + visible).min(rows);

        let mut lines = Column::new().width(Length::Fill).padding(Padding {
            left: PILL_INSET,
            right: PILL_INSET + SCROLLBAR_GUTTER,
            ..Padding::ZERO
        });
        lines = lines.push(Space::new().height(first as f32 * grid.cell_height));
        for line in first..last {
            let mut cells = Row::new().width(Length::Fill).height(grid.cell_height);
            for column in 0..grid.columns {
                let index = line * grid.columns + column;
                cells = cells.push(match browser.entries.get(index) {
                    Some(entry) => self.grid_cell(browser, focused, index, entry, grid),
                    // The last row may be short.
                    None => Space::new().width(Length::FillPortion(1)).into(),
                });
            }
            lines = lines.push(cells);
        }
        lines.push(Space::new().height((rows - last) as f32 * grid.cell_height))
    }

    /// One thing in a grid: its picture or icon, and its name under it.
    /// It is a `row` to the theme, with a row's states.
    fn grid_cell<'a>(
        &'a self,
        browser: &'a Browser,
        focused: bool,
        index: usize,
        entry: &'a Entry,
        grid: Grid,
    ) -> Element<'a, Message> {
        let marked = browser.marked.contains(&entry.path);
        let mut states: Vec<&str> = Vec::with_capacity(5);
        if index == browser.cursor {
            states.push("selected");
        }
        if !focused {
            states.push("unfocused");
        }
        if marked {
            states.push("marked");
        }
        if entry.is_dir {
            states.push("folder");
        }
        if self.hover == Some(Hover::Row(browser.id, index)) {
            states.push("hover");
        }
        if self.drop_over == Some((browser.id, Some(index))) {
            states.push("drop");
        }
        let row: [Node<'_>; 2] = [("files", &[]), ("row", &states)];
        let look = self.part(&row);
        let inside = |leaf: &'static str| self.part(&[row[0], row[1], (leaf, &[])]);

        // The picture of what the file holds, where there is one.
        let drawn = inside("icon");
        let thumb = self
            .thumbs
            .get(&entry.path)
            .and_then(|thumb| thumb.handle.clone());
        let picture: Element<'a, Message> = match thumb {
            Some(handle) => iced::widget::image(handle)
                .width(grid.icon)
                .height(grid.icon)
                .content_fit(iced::ContentFit::Contain)
                .into(),
            None => self.big_icon(entry, drawn.color, grid.icon),
        };
        let mut pictured = Stack::new().push(
            container(picture)
                .width(Length::Fill)
                .height(grid.icon)
                .align_x(Alignment::Center)
                .align_y(Alignment::Center),
        );
        // A tick in the corner once it is marked.
        if marked {
            let under = self.part(&[row[0]]);
            pictured = pictured.push(
                container(self.icon(Icon::Check, drawn.color))
                    .padding(3)
                    .style(move |_| container::Style {
                        background: under.fill(),
                        border: border::rounded(999.0),
                        ..container::Style::default()
                    }),
            );
        }

        let name_look = inside("name");
        let found = self
            .active_query()
            .and_then(|query| search::find(&entry.name, query));
        let name: Element<'a, Message> = match found {
            Some(range) => {
                let spans: Vec<text::Span<'a, (), iced::Font>> = vec![
                    span(&entry.name[..range.start]),
                    marked_span(&entry.name[range.clone()], &inside("match")),
                    span(&entry.name[range.end..]),
                ];
                rich_text(spans)
                    .size(name_look.sized(0.0))
                    .font(name_look.font)
                    .color(name_look.color)
                    .width(Length::Fill)
                    .align_x(text::Alignment::Center)
                    .wrapping(text::Wrapping::WordOrGlyph)
                    .into()
            }
            None => self
                .words(&name_look, entry.name.as_str())
                .width(Length::Fill)
                .align_x(text::Alignment::Center)
                .wrapping(text::Wrapping::WordOrGlyph)
                .into(),
        };
        // A name longer than its lines is cut off there.
        let name = container(name)
            .width(Length::Fill)
            .height(CELL_LINES * self.name_line())
            .clip(true);

        let pill = container(column![pictured, name].spacing(CELL_GAP))
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding {
                top: CELL_TOP,
                bottom: CELL_BOTTOM,
                left: 4.0,
                right: 4.0,
            })
            .clip(true)
            .style(move |_| container::Style {
                background: look.fill(),
                border: look.border,
                ..container::Style::default()
            });
        let cell = container(pill)
            .width(Length::FillPortion(1))
            .height(grid.cell_height)
            .padding(CELL_SPACE);

        let browser = browser.id;
        mouse_area(cell)
            .on_press(Message::RowPressed { browser, index })
            .on_double_click(Message::RowOpened { browser, index })
            .on_right_press(Message::MenuOpen(crate::app::MenuOn::Row {
                browser,
                index,
            }))
            .on_move(move |_| Message::Hovered(Hover::Row(browser, index)))
            .on_exit(Message::Unhovered(Hover::Row(browser, index)))
            .into()
    }

    /// The icon of a thing in a grid, `side` pixels across: the desktop's
    /// at that size, or DHD's own drawn a little smaller, being a line
    /// drawing that grows heavy.
    fn big_icon<'a>(&self, entry: &Entry, color: Color, side: f32) -> Element<'a, Message> {
        let themed = self.desktop_icons.as_ref().and_then(|desktop| {
            if entry.is_dir {
                desktop.folder(side as u32)
            } else {
                desktop.file(&entry.name, side as u32)
            }
        });
        match themed {
            Some(crate::icons::Shown::Drawing(handle)) => {
                svg(handle).width(side).height(side).into()
            }
            Some(crate::icons::Shown::Picture(handle)) => {
                iced::widget::image(handle).width(side).height(side).into()
            }
            None => {
                let icon = match entry.is_dir {
                    true => Icon::Folder,
                    false => Icon::for_file(&entry.name),
                };
                let small = (side * 0.6).round();
                svg(icon.handle())
                    .width(small)
                    .height(small)
                    .style(move |_, _| svg::Style { color: Some(color) })
                    .into()
            }
        }
    }

    /// The Miller column: the names in the parent folder, with the current
    /// folder picked out. It does not scroll; it shows the stretch of the
    /// parent around the current folder. Click a folder to go there.
    fn parent_column<'a>(&'a self, browser: &'a Browser) -> Element<'a, Message> {
        let style = &self.style;
        let width = self.config.layout.parent_width;

        let Some(peek) = browser
            .parent
            .as_ref()
            .filter(|peek| browser.cwd.parent() == Some(peek.path.as_path()))
        else {
            return self.side_pane("parent", Space::new().into(), width);
        };

        let current = browser.cwd.file_name().and_then(|name| name.to_str());
        let here = peek
            .names
            .iter()
            .position(|name| Some(name.name.as_str()) == current);

        // The header row of the list beside it is left empty here too, so
        // the two line up.
        let fits = ((self.viewport_height(browser) / style.row_height) as usize).max(1);
        let first = here
            .unwrap_or(0)
            .saturating_sub(fits / 2)
            .min(peek.names.len().saturating_sub(fits));

        let mut rows = Column::new().push(Space::new().height(style.row_height));
        for (index, name) in peek.names.iter().enumerate().skip(first).take(fits) {
            let is_here = Some(index) == here;
            let mut states: Vec<&str> = Vec::new();
            if is_here {
                states.push("current");
            }
            if name.is_dir {
                states.push("folder");
            }
            let (idle, hover) = self.pressable(&[("parent", &[])], "row", &states);
            let suffix = if name.is_dir { "/" } else { "" };
            let cell = container(self.shaped(&idle, format!("{}{suffix}", name.name), 0.0))
                .height(Length::Fill)
                .align_y(Alignment::Center)
                .clip(true);

            let mut item = button(cell)
                .width(Length::Fill)
                .height(style.row_height)
                .padding(Padding::from([0.0, SIDE_PADDING]))
                .style(move |_, status| {
                    let look = match status {
                        button::Status::Hovered | button::Status::Pressed => hover,
                        _ => idle,
                    };
                    button::Style {
                        background: look.fill(),
                        text_color: look.color,
                        border: look.border,
                        ..button::Style::default()
                    }
                });
            if name.is_dir && !is_here {
                item = item.on_press(Message::GoTo(peek.path.join(&name.name)));
            }
            rows = rows.push(item);
        }

        self.side_pane("parent", rows.into(), width)
    }

    fn file_row<'a>(
        &'a self,
        browser: &'a Browser,
        focused: bool,
        index: usize,
        entry: &'a Entry,
    ) -> Element<'a, Message> {
        let style = &self.style;
        let marked = browser.marked.contains(&entry.path);

        // What the row is, for the theme's rules: under the cursor, in a
        // pane without the keyboard, marked, a folder, under the mouse.
        // Told of the mouse on every move, not only on entering, since the
        // rows shift under a still mouse when the list scrolls.
        let mut states: Vec<&str> = Vec::with_capacity(5);
        if index == browser.cursor {
            states.push("selected");
        }
        if !focused {
            states.push("unfocused");
        }
        if marked {
            states.push("marked");
        }
        if entry.is_dir {
            states.push("folder");
        }
        if self.hover == Some(Hover::Row(browser.id, index)) {
            states.push("hover");
        }
        // The folder that files being dragged would go into.
        if self.drop_over == Some((browser.id, Some(index))) {
            states.push("drop");
        }
        let row: [Node<'_>; 2] = [("files", &[]), ("row", &states)];
        let look = self.part(&row);
        let inside = |leaf: &'static str| self.part(&[row[0], row[1], (leaf, &[])]);

        let mut suffix = String::new();
        if let Some(target) = &entry.link_target {
            suffix.push_str(&format!(" → {}", target.display()));
        }

        // The icon says what the entry is; a tick stands in once it is
        // marked.
        let picture = inside("icon");
        let icon = if marked {
            self.icon(Icon::Check, picture.color)
        } else {
            self.entry_icon(entry, picture.color)
        };

        let name_look = inside("name");
        let found = self
            .active_query()
            .and_then(|query| search::find(&entry.name, query));
        let name: Element<'a, Message> = match found {
            // Draw the matching part of the name on the search colour.
            Some(range) => {
                let spans: Vec<text::Span<'a, (), iced::Font>> = vec![
                    span(&entry.name[..range.start]),
                    marked_span(&entry.name[range.clone()], &inside("match")),
                    span(format!("{}{suffix}", &entry.name[range.end..])),
                ];
                rich_text(spans)
                    .size(name_look.sized(0.0))
                    .font(name_look.font)
                    .color(name_look.color)
                    .wrapping(text::Wrapping::None)
                    .into()
            }
            None => self
                .words(&name_look, format!("{}{suffix}", entry.name))
                .into(),
        };
        let size = if entry.is_dir {
            match self.sizes.get(&entry.path) {
                Some(known) => known.bytes.map_or("—".to_string(), format::size),
                // Still to be added up.
                None if !entry.is_symlink
                    && entry
                        .path
                        .parent()
                        .is_some_and(|folder| self.sizes_wanted_in(folder)) =>
                {
                    "…".to_string()
                }
                None => "—".to_string(),
            }
        } else {
            format::size(entry.size)
        };

        let columns = self.columns();
        let mut named = Row::new()
            .spacing(ICON_GAP)
            .align_y(Alignment::Center)
            .width(Length::Fill);
        // How far to go to reach it, for a number typed before a key.
        if let (Some(number), Some(width)) =
            (self.row_number(browser, index), self.number_column(browser))
        {
            named = named.push(
                self.words(&inside("number"), number.to_string())
                    .width(width)
                    .align_x(Alignment::End),
            );
        }
        named = named
            .push(icon)
            .push(container(name).width(Length::Fill).clip(true));
        let mut line = row![named].spacing(SIDE_PADDING).align_y(Alignment::Center);
        // What a plugin has to say of it, in a few letters: "M" from git.
        if let Some(tag) = self.tag_of(&entry.path) {
            line = line.push(self.words(&inside("tag"), tag));
        }
        if columns.size {
            line = line.push(
                self.words(&inside("size"), size)
                    .width(self.size_column())
                    .align_x(Alignment::End),
            );
        }
        if columns.date {
            line = line.push(
                self.words(&inside("date"), format::date(entry.modified))
                    .width(self.date_column()),
            );
        }

        // The highlight is a rounded shape that stops short of the pane's
        // edges; the padding inside and outside it adds up to the list's.
        let pill = container(line)
            .width(Length::Fill)
            .height(Length::Fill)
            .padding(Padding::from([0.0, SIDE_PADDING - PILL_INSET]))
            .align_y(Alignment::Center)
            .clip(true)
            .style(move |_| container::Style {
                background: look.fill(),
                border: look.border,
                ..container::Style::default()
            });
        let cell = container(pill)
            .width(Length::Fill)
            .height(style.row_height)
            .padding(Padding {
                top: 1.0,
                bottom: 1.0,
                left: PILL_INSET,
                right: PILL_INSET + SCROLLBAR_GUTTER,
            });

        let browser = browser.id;
        mouse_area(cell)
            .on_press(Message::RowPressed { browser, index })
            .on_double_click(Message::RowOpened { browser, index })
            .on_right_press(Message::MenuOpen(crate::app::MenuOn::Row {
                browser,
                index,
            }))
            .on_move(move |_| Message::Hovered(Hover::Row(browser, index)))
            .on_exit(Message::Unhovered(Hover::Row(browser, index)))
            .into()
    }

    // --- Preview ------------------------------------------------------------

    /// The entry under the cursor: its details, then what is inside it.
    fn preview(&self) -> Element<'_, Message> {
        let style = &self.style;
        let width = self.config.layout.preview_width;

        let Some(entry) = self.browser().current() else {
            return self.side_pane("preview", Space::new().into(), width);
        };
        let content = self.previews.content_for(entry);
        let pane: [Node<'_>; 1] = [("preview", &[])];
        let inside = |leaf: &'static str, states: &[&str]| self.part(&[pane[0], (leaf, states)]);
        let (label, value, note) = (
            inside("label", &[]),
            inside("value", &[]),
            inside("note", &[]),
        );

        let kind = match (entry.is_symlink, entry.is_dir) {
            (true, true) => "Link to folder",
            (true, false) => "Link",
            (false, true) => "Folder",
            (false, false) => "File",
        };
        let mut facts: Vec<(&str, String)> = vec![("Kind", kind.to_string())];
        match content {
            Some(Content::Directory { total, .. }) => {
                facts.push(("Contains", format::count(*total, "item")));
                if let Some(bytes) = self.sizes.get(&entry.path).and_then(|known| known.bytes) {
                    facts.push(("Size", format::size(bytes)));
                }
            }
            _ if !entry.is_dir => facts.push(("Size", format::size(entry.size))),
            _ => {}
        }
        if let Some(Content::Picture {
            original: Some((width, height)),
            ..
        }) = content
        {
            facts.push(("Picture", format!("{width} × {height}")));
        }
        // Among the files opened lately, what is listed is when it was
        // opened: when it was changed is in its properties.
        let dated = if self.in_recent() {
            "Opened"
        } else {
            "Modified"
        };
        facts.push((dated, format::date(entry.modified)));
        facts.push((
            "Mode",
            format::permissions(entry.mode, entry.is_dir, entry.is_symlink),
        ));
        if let Some(target) = &entry.link_target {
            facts.push(("Target", target.display().to_string()));
        }

        let mut details = Column::new().spacing(4).padding(SIDE_PADDING);
        let title = inside("title", when(entry.is_dir, &["folder"]));
        details = details.push(
            text(entry.name.as_str())
                .size(title.sized(2.0))
                .font(title.font)
                .color(title.color)
                .wrapping(text::Wrapping::WordOrGlyph),
        );
        details = details.push(Space::new().height(4));
        for (title, fact) in facts {
            details = details.push(
                row![
                    self.words(&label, title).width(style.font_size * 5.0),
                    self.words(&value, fact)
                        .width(Length::Fill)
                        .wrapping(text::Wrapping::WordOrGlyph),
                ]
                .spacing(SIDE_PADDING),
            );
        }

        let body: Element<'_, Message> = match content {
            // Still being worked out.
            None => Space::new().into(),
            Some(Content::Nothing(reason)) => container(
                self.words(&note, reason.as_str())
                    .wrapping(text::Wrapping::WordOrGlyph),
            )
            .padding(SIDE_PADDING)
            .into(),
            Some(Content::Code { lines, truncated }) => {
                let mut spans: Vec<text::Span<'_, (), iced::Font>> = Vec::new();
                for line in lines {
                    for part in line {
                        let [r, g, b] = part.color;
                        spans.push(span(part.text.as_str()).color(Color::from_rgb8(r, g, b)));
                    }
                    spans.push(span("\n"));
                }
                if *truncated {
                    spans.push(span("…").color(note.color));
                }
                let look = inside("text", &[]);
                scrollable(
                    container(
                        rich_text(spans)
                            .size(look.sized(-1.0))
                            .font(iced::Font::MONOSPACE)
                            .color(look.color)
                            .wrapping(text::Wrapping::None),
                    )
                    .padding(SIDE_PADDING),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            }
            Some(Content::Text(lines)) => {
                let look = inside("text", &[]);
                scrollable(
                    container(
                        text(lines.as_str())
                            .size(look.sized(-1.0))
                            .font(iced::Font::MONOSPACE)
                            .color(look.color)
                            .wrapping(text::Wrapping::None),
                    )
                    .padding(SIDE_PADDING),
                )
                .width(Length::Fill)
                .height(Length::Fill)
                .into()
            }
            // As wide as the pane, or as tall, whichever it reaches first,
            // and kept at the top.
            Some(Content::Picture { handle, .. }) => {
                container(iced::widget::image(handle.clone()).width(Length::Fill))
                    .padding(SIDE_PADDING)
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
            Some(Content::Directory { names, total }) => {
                let mut rows = Column::new();
                if names.is_empty() {
                    rows = rows.push(self.words(&note, "Empty folder"));
                }
                let (file, folder) = (inside("entry", &[]), inside("entry", &["folder"]));
                for name in names {
                    let suffix = if name.is_dir { "/" } else { "" };
                    let look = if name.is_dir { &folder } else { &file };
                    rows = rows.push(
                        container(self.words(look, format!("{}{suffix}", name.name)))
                            .height(style.row_height)
                            .align_y(Alignment::Center),
                    );
                }
                if *total > names.len() {
                    rows =
                        rows.push(self.words(&note, format!("… and {} more", total - names.len())));
                }
                scrollable(container(rows).padding(Padding::from([4.0, SIDE_PADDING])))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .into()
            }
        };

        self.side_pane(
            "preview",
            column![
                details,
                self.horizontal_line(),
                container(body).clip(true).height(Length::Fill)
            ]
            .into(),
            width,
        )
    }
}

/// The states a part is in when it has one or none: `when(sorted,
/// &["sorted"])`.
/// What is said before something is done as administrator. A request to
/// replace says that what goes is gone, whichever way it replaces: one
/// that is gone on with replaces only what is unlike, and that is as lost.
pub(crate) fn admin_warning(request: &dhd_core::elevated::Request) -> String {
    use dhd_core::elevated::Request;
    use dhd_core::ops::Clash;
    let mut about = "You are not allowed to do this here. Your desktop will ask for the \
                     administrator's password, and this one thing will be done. What it makes \
                     belongs to the administrator."
        .to_string();
    if matches!(
        request,
        Request::Copy {
            clash: Clash::Replace | Clash::ReplaceUnlike,
            ..
        } | Request::Move {
            clash: Clash::Replace | Clash::ReplaceUnlike,
            ..
        }
    ) {
        about.push_str(" What it replaces is not put in the trash: it is gone for good.");
    }
    about
}

fn when<'a>(on: bool, states: &'a [&'a str]) -> &'a [&'a str] {
    if on { states } else { &[] }
}

/// A part that holds others, as a container draws it.
/// The buttons at the foot of a panel, against its right edge. Those that
/// do not fit on one line go on to another, so that none is squeezed out
/// of sight: the last, which `enter` or `esc` presses, least of all.
fn answer_lines<'a>(buttons: Row<'a, Message>) -> Element<'a, Message> {
    container(
        buttons
            .wrap()
            .vertical_spacing(8)
            .align_x(iced::alignment::Horizontal::Right),
    )
    .width(Length::Fill)
    .align_x(Alignment::End)
    .into()
}

fn panel(look: &Part) -> container::Style {
    container::Style {
        background: look.fill(),
        text_color: Some(look.color),
        border: look.border,
        ..container::Style::default()
    }
}

/// The letters a search matched, picked out as the theme has it.
fn marked_span<'a>(content: &'a str, look: &Part) -> text::Span<'a, (), iced::Font> {
    let mut found = span(content).color(look.color).border(look.border);
    if let Some(fill) = look.background {
        found = found.background(fill);
    }
    found
}
