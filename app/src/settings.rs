//! The user's choices, kept in `%APPDATA%\Diafano\settings.ini`: one section per taskbar
//! state, each with its own look.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Accent {
    /// As if Diafano were not running.
    Normal,
    /// The tint colour, solid.
    Opaque,
    /// The tint colour, see-through.
    Clear,
}

impl Accent {
    pub const ALL: [Accent; 3] = [Accent::Normal, Accent::Opaque, Accent::Clear];

    pub fn key(self) -> &'static str {
        match self {
            Accent::Normal => "normal",
            Accent::Opaque => "opaque",
            Accent::Clear => "clear",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Accent::Normal => "Normal",
            Accent::Opaque => "Opaque",
            Accent::Clear => "Clear",
        }
    }
}

/// What the taskbar is showing over or next to.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Desktop,
    VisibleWindow,
    MaximisedWindow,
    StartOpened,
    SearchOpened,
    TaskViewOpened,
    BatterySaver,
}

impl State {
    pub const ALL: [State; 7] = [
        State::Desktop,
        State::VisibleWindow,
        State::MaximisedWindow,
        State::StartOpened,
        State::SearchOpened,
        State::TaskViewOpened,
        State::BatterySaver,
    ];

    pub fn key(self) -> &'static str {
        match self {
            State::Desktop => "desktop",
            State::VisibleWindow => "visible_window",
            State::MaximisedWindow => "maximised_window",
            State::StartOpened => "start_opened",
            State::SearchOpened => "search_opened",
            State::TaskViewOpened => "task_view_opened",
            State::BatterySaver => "battery_saver",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            State::Desktop => "Desktop",
            State::VisibleWindow => "Visible window",
            State::MaximisedWindow => "Maximised window",
            State::StartOpened => "Start opened",
            State::SearchOpened => "Search opened",
            State::TaskViewOpened => "Task View opened",
            State::BatterySaver => "Battery saver",
        }
    }

    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Appearance {
    /// Desktop is always enabled: it is what shows when no other state applies.
    pub enabled: bool,
    pub accent: Accent,
    /// 0xRRGGBB
    pub tint: u32,
    /// How strong the tint is, 0 to 100. Opaque always uses 100.
    pub strength: u8,
    /// Show the thin line along the taskbar's top edge.
    pub line: bool,
}

impl Appearance {
    /// The tint as the accent policy wants it: 0xAABBGGRR.
    pub fn gradient_color(&self) -> u32 {
        let strength = if self.accent == Accent::Opaque {
            100
        } else {
            self.strength.min(100)
        };
        let alpha = (strength as u32 * 255 + 50) / 100;
        let (r, g, b) = (
            (self.tint >> 16) & 0xff,
            (self.tint >> 8) & 0xff,
            self.tint & 0xff,
        );
        alpha << 24 | b << 16 | g << 8 | r
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    pub appearances: [Appearance; 7],
}

impl Default for Settings {
    fn default() -> Self {
        let clear = Appearance {
            enabled: true,
            accent: Accent::Clear,
            tint: 0,
            strength: 0,
            line: false,
        };
        let normal = Appearance {
            enabled: true,
            accent: Accent::Normal,
            tint: 0,
            strength: 0,
            line: true,
        };
        let off = Appearance {
            enabled: false,
            ..clear
        };
        let mut appearances = [off; 7];
        appearances[State::Desktop.index()] = clear;
        appearances[State::MaximisedWindow.index()] = normal;
        appearances[State::StartOpened.index()] = normal;
        Settings { appearances }
    }
}

impl Settings {
    pub fn get(&self, state: State) -> &Appearance {
        &self.appearances[state.index()]
    }

    pub fn get_mut(&mut self, state: State) -> &mut Appearance {
        &mut self.appearances[state.index()]
    }

    pub fn load() -> Settings {
        let mut settings = Settings::default();
        let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return settings;
        };
        let mut section = None;
        for line in text.lines() {
            let line = line.trim();
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = State::ALL.into_iter().find(|s| s.key() == name.trim());
                continue;
            }
            let (Some(state), Some((key, value))) = (section, line.split_once('=')) else {
                continue;
            };
            let (key, value) = (key.trim(), value.trim());
            let appearance = settings.get_mut(state);
            match key {
                "enabled" => appearance.enabled = value == "true" || state == State::Desktop,
                "accent" => {
                    if let Some(accent) = Accent::ALL.into_iter().find(|a| a.key() == value) {
                        appearance.accent = accent;
                    }
                }
                "tint" => {
                    if let Ok(tint) = u32::from_str_radix(value.trim_start_matches('#'), 16) {
                        appearance.tint = tint & 0xffffff;
                    }
                }
                "strength" => {
                    if let Ok(strength) = value.parse::<u8>() {
                        appearance.strength = strength.min(100);
                    }
                }
                "line" => appearance.line = value == "true",
                _ => {}
            }
        }
        settings
    }

    pub fn save(&self) {
        let Some(path) = path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let mut text = String::from(
            "; Diafano settings. Saved changes apply straight away.\n\
             ; accent: normal, opaque or clear. tint: #RRGGBB. strength: 0 to 100.\n",
        );
        for state in State::ALL {
            let a = self.get(state);
            text += &format!("\n[{}]\n", state.key());
            if state != State::Desktop {
                text += &format!("enabled={}\n", a.enabled);
            }
            text += &format!(
                "accent={}\ntint=#{:06X}\nstrength={}\nline={}\n",
                a.accent.key(),
                a.tint,
                a.strength,
                a.line
            );
        }
        let _ = std::fs::write(path, text);
    }
}

pub fn path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Diafano").join("settings.ini"))
}
