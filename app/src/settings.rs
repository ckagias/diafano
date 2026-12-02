//! The user's choices, kept in `%APPDATA%\Diafano\settings.ini`.

use std::path::PathBuf;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Settings {
    /// 0xRRGGBB
    pub tint: u32,
    /// How strong the tint is, 0 to 100.
    pub strength: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Settings { tint: 0x000000, strength: 0 }
    }
}

impl Settings {
    /// The tint as the accent policy wants it: 0xAABBGGRR.
    pub fn gradient_color(&self) -> u32 {
        let alpha = (self.strength.min(100) as u32 * 255 + 50) / 100;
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
            "tint=#{:06X}\nstrength={}\n",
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
