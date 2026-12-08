//! Remembers which directories are visited, so they can be ranked by how
//! often and how recently ("frecency"). The scheme follows zoxide.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

const HOUR: u64 = 60 * 60;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

/// When the ranks add up to more than this, every entry is aged.
const MAX_TOTAL_RANK: f64 = 10_000.0;

#[derive(Debug, Clone, PartialEq)]
struct Visit {
    path: PathBuf,
    /// Grows by one per visit and shrinks when the store ages.
    rank: f64,
    /// Seconds since the Unix epoch.
    last: u64,
}

impl Visit {
    fn score(&self, now: u64) -> f64 {
        let age = now.saturating_sub(self.last);
        let recency = if age < HOUR {
            4.0
        } else if age < DAY {
            2.0
        } else if age < WEEK {
            0.5
        } else {
            0.25
        };
        self.rank * recency
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Frecency {
    visits: Vec<Visit>,
}

impl Frecency {
    /// Reads the store. A missing or damaged file gives an empty store, and
    /// damaged lines are skipped.
    pub fn load(file: &Path) -> Self {
        let text = fs::read_to_string(file).unwrap_or_default();
        Self::parse(&text)
    }

    /// One visit per line: rank, last visit, path, separated by tabs.
    pub fn parse(text: &str) -> Self {
        let visits = text
            .lines()
            .filter_map(|line| {
                let mut fields = line.splitn(3, '\t');
                let rank: f64 = fields.next()?.parse().ok()?;
                let last: u64 = fields.next()?.parse().ok()?;
                let path = fields.next().filter(|p| p.starts_with('/'))?;
                (rank.is_finite() && rank > 0.0).then(|| Visit {
                    path: PathBuf::from(path),
                    rank,
                    last,
                })
            })
            .collect();
        Self { visits }
    }

    pub fn serialize(&self) -> String {
        self.visits
            .iter()
            .filter_map(|visit| {
                Some(format!(
                    "{}\t{}\t{}\n",
                    visit.rank,
                    visit.last,
                    visit.path.to_str()?
                ))
            })
            .collect()
    }

    /// Records a visit to `dir` at time `now` (seconds since the epoch).
    /// Paths that cannot be stored on one line of text are ignored.
    pub fn visit(&mut self, dir: &Path, now: u64) {
        let storable = dir
            .to_str()
            .is_some_and(|text| text.starts_with('/') && !text.contains(['\n', '\t']));
        if !storable {
            return;
        }

        match self.visits.iter_mut().find(|visit| visit.path == dir) {
            Some(visit) => {
                visit.rank += 1.0;
                visit.last = now;
            }
            None => self.visits.push(Visit {
                path: dir.to_path_buf(),
                rank: 1.0,
                last: now,
            }),
        }

        // Age the store so old habits fade and it cannot grow forever.
        let total: f64 = self.visits.iter().map(|visit| visit.rank).sum();
        if total > MAX_TOTAL_RANK {
            for visit in &mut self.visits {
                visit.rank *= 0.9;
            }
            self.visits.retain(|visit| visit.rank >= 1.0);
        }
    }

    pub fn remove(&mut self, dir: &Path) {
        self.visits.retain(|visit| visit.path != dir);
    }

    /// Directories from most to least frecent.
    pub fn ranked(&self, now: u64) -> Vec<&Path> {
        let mut visits: Vec<&Visit> = self.visits.iter().collect();
        visits.sort_by(|a, b| {
            b.score(now)
                .total_cmp(&a.score(now))
                .then_with(|| a.path.cmp(&b.path))
        });
        visits
            .into_iter()
            .map(|visit| visit.path.as_path())
            .collect()
    }

    pub fn is_empty(&self) -> bool {
        self.visits.is_empty()
    }
}

/// Writes `contents` to `file` by way of a temporary file, so a crash never
/// leaves a half-written store behind.
pub fn write_atomically(file: &Path, contents: &str) -> io::Result<()> {
    if let Some(parent) = file.parent() {
        fs::create_dir_all(parent)?;
    }
    let temporary = file.with_extension("tmp");
    fs::write(&temporary, contents)?;
    fs::rename(&temporary, file)
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOW: u64 = 1_800_000_000;

    #[test]
    fn frequent_and_recent_directories_rank_first() {
        let mut store = Frecency::default();
        for _ in 0..3 {
            store.visit(Path::new("/often"), NOW - 2 * DAY);
        }
        store.visit(Path::new("/just-now"), NOW);
        store.visit(Path::new("/long-ago"), NOW - 30 * DAY);

        // /just-now: 1 × 4 = 4; /often: 3 × 0.5 = 1.5; /long-ago: 1 × 0.25.
        assert_eq!(
            store.ranked(NOW),
            [
                Path::new("/just-now"),
                Path::new("/often"),
                Path::new("/long-ago")
            ]
        );
    }

    #[test]
    fn round_trips_through_text() {
        let mut store = Frecency::default();
        store.visit(Path::new("/home/user/My Files"), NOW);
        store.visit(Path::new("/home/user/My Files"), NOW + 5);
        store.visit(Path::new("/tmp"), NOW);

        let text = store.serialize();
        assert_eq!(Frecency::parse(&text), store);
        assert!(text.contains("2\t1800000005\t/home/user/My Files\n"));
    }

    #[test]
    fn damaged_lines_are_skipped() {
        let store = Frecency::parse(
            "garbage\n1\t5\t/ok\nNaN\t5\t/nan\n-1\t5\t/neg\n1\tx\t/bad\n2\t5\trelative\n",
        );
        assert_eq!(store.ranked(NOW), [Path::new("/ok")]);
    }

    #[test]
    fn unstorable_paths_are_ignored() {
        let mut store = Frecency::default();
        store.visit(Path::new("/has\nnewline"), NOW);
        store.visit(Path::new("relative"), NOW);
        assert!(store.is_empty());
    }

    #[test]
    fn ageing_keeps_the_store_bounded() {
        let mut store = Frecency::default();
        store.visit(Path::new("/rare"), NOW);
        for _ in 0..10_001 {
            store.visit(Path::new("/busy"), NOW);
        }
        assert_eq!(
            store.ranked(NOW),
            [Path::new("/busy")],
            "rank 1 × 0.9 is dropped"
        );
        let total: f64 = store.visits.iter().map(|v| v.rank).sum();
        assert!(total <= MAX_TOTAL_RANK);
    }

    #[test]
    fn remove_and_save_load() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("state/dhd/frecency.tsv");
        let mut store = Frecency::default();
        store.visit(Path::new("/a"), NOW);
        store.visit(Path::new("/b"), NOW);
        store.remove(Path::new("/a"));

        write_atomically(&file, &store.serialize()).unwrap();
        assert_eq!(Frecency::load(&file), store);
        assert!(!file.with_extension("tmp").exists());
        assert!(Frecency::load(&dir.path().join("missing")).is_empty());
    }
}
