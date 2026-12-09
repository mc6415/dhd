//! Moving pictures for the README, drawn without a window: a film is a
//! run of numbered frames in `target/screenshots`, and a list beside them
//! of how long each is shown. `dist/screenshots.sh` makes a GIF of each.

use std::fs;
use std::path::{Path, PathBuf};

pub struct Film {
    name: String,
    /// How long each frame so far is shown, in hundredths of a second.
    shown: Vec<u32>,
}

fn directory() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/screenshots")
}

impl Film {
    /// A film of this name, with what an earlier run left of it cleared
    /// away. No film's name may begin another's.
    pub fn new(name: &str) -> Self {
        let directory = directory();
        fs::create_dir_all(&directory).unwrap();
        for entry in fs::read_dir(&directory).unwrap().flatten() {
            let file = entry.file_name().to_string_lossy().into_owned();
            if file.starts_with(&format!("anim-{name}-")) || file == format!("anim-{name}.txt") {
                fs::remove_file(entry.path()).unwrap();
            }
        }
        Self {
            name: name.to_string(),
            shown: Vec::new(),
        }
    }

    /// The name to draw the next frame under, which is then shown for this
    /// many hundredths of a second.
    pub fn frame(&mut self, hundredths: u32) -> String {
        self.shown.push(hundredths);
        format!("anim-{}-{:02}", self.name, self.shown.len() - 1)
    }

    /// Writes the list of frames: on each line a file's name and how long
    /// it is shown.
    pub fn finish(self) {
        let mut list = String::new();
        for (number, hundredths) in self.shown.iter().enumerate() {
            list.push_str(&format!(
                "anim-{}-{number:02}-tiny-skia.png {hundredths}\n",
                self.name
            ));
        }
        fs::write(directory().join(format!("anim-{}.txt", self.name)), list).unwrap();
    }
}
