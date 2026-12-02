//! The user's choices, kept in `%APPDATA%\Diafano\settings.ini`.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    Clear,
    Blur,
    Acrylic,
}

impl Look {
    pub const ALL: [Look; 3] = [Look::Clear, Look::Blur, Look::Acrylic];

    pub fn name(self) -> &'static str {
        match self {
            Look::Clear => "clear",
            Look::Blur => "blur",
            Look::Acrylic => "acrylic",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Look::Clear => "Clear",
            Look::Blur => "Blur",
            Look::Acrylic => "Acrylic",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    pub look: Look,
    /// 0xRRGGBB
    pub tint: u32,
    /// How strong the tint is, 0 to 100.
    pub strength: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { look: Look::Clear, tint: 0x000000, strength: 0 }
    }
}

impl Settings {
    /// The tint as the accent policy wants it: 0xAABBGGRR.
    pub fn gradient_color(&self) -> u32 {
        let mut alpha = (self.strength.min(100) as u32 * 255 + 50) / 100;
        // Acrylic with no alpha at all is drawn as if there were no accent.
        if self.look == Look::Acrylic {
            alpha = alpha.max(1);
        }
        let (r, g, b) = ((self.tint >> 16) & 0xff, (self.tint >> 8) & 0xff, self.tint & 0xff);
        alpha << 24 | b << 16 | g << 8 | r
    }

    pub fn load() -> Settings {
        let mut settings = Settings::default();
        let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else {
            return settings;
        };
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else { continue };
            let value = value.trim();
            match key.trim() {
                "look" => {
                    if let Some(look) = Look::ALL.into_iter().find(|l| l.name() == value) {
                        settings.look = look;
                    }
                }
                "tint" => {
                    if let Ok(tint) = u32::from_str_radix(value.trim_start_matches('#'), 16) {
                        settings.tint = tint & 0xffffff;
                    }
                }
                "strength" => {
                    if let Ok(strength) = value.parse::<u8>() {
                        settings.strength = strength.min(100);
                    }
                }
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
        let text = format!(
            "look={}\ntint=#{:06X}\nstrength={}\n",
            self.look.name(),
            self.tint,
            self.strength
        );
        let _ = std::fs::write(path, text);
    }
}

fn path() -> Option<PathBuf> {
    let appdata = std::env::var_os("APPDATA")?;
    Some(PathBuf::from(appdata).join("Diafano").join("settings.ini"))
}
