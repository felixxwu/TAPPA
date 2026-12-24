//! The song table: ids, tempo, segment files and which songs suit menus and rallies. Decoding the files lives in the app.

#[derive(Clone, Debug)]
pub struct Song {
    pub id: String,
    pub bpm: f64,
    pub segments: usize,
    pub title: String,
}

pub struct Library {
    pub songs: Vec<Song>,
    pub menu_pool: Vec<String>,
    pub rally_pool: Vec<String>,
}

const SONGS: [(&str, f64, &str, &str); 6] = [
    ("echo_chamber", 168.0, "echochamber", "Echo Chamber"),
    ("skillz", 170.0, "skillz", "Skillz"),
    ("deadlock", 174.0, "deadlock", "Deadlock"),
    ("nightandday", 171.0, "nightandday", "Night and Day"),
    ("threaded", 174.0, "threaded", "Threaded"),
    ("whoyouare", 174.0, "whoyouare", "Who You Are"),
];
const SEGMENTS: usize = 4;
const MENU: [&str; 2] = ["echo_chamber", "skillz"];
const RALLY: [&str; 5] = ["skillz", "deadlock", "nightandday", "threaded", "whoyouare"];

impl Library {
    pub fn authored() -> Library {
        Library {
            songs: SONGS.iter().map(|&(id, bpm, _, title)| Song { id: id.into(), bpm, segments: SEGMENTS, title: title.into() }).collect(),
            menu_pool: MENU.iter().map(|s| s.to_string()).collect(),
            rally_pool: RALLY.iter().map(|s| s.to_string()).collect(),
        }
    }

    pub fn song(&self, id: &str) -> Option<&Song> {
        self.songs.iter().find(|s| s.id == id)
    }

    pub fn track_id(&self, id: &str, segment: usize) -> Option<u16> {
        let i = self.songs.iter().position(|s| s.id == id)?;
        (segment < self.songs[i].segments).then(|| (i * SEGMENTS + segment) as u16)
    }
}

pub fn same_song_ids(id: u16) -> impl Iterator<Item = u16> {
    let (song, segment) = (id as usize / SEGMENTS, id as usize % SEGMENTS);
    (1..SEGMENTS).map(move |k| (song * SEGMENTS + (segment + k) % SEGMENTS) as u16)
}

pub fn authored_files() -> Vec<(u16, String)> {
    SONGS.iter().enumerate().flat_map(|(i, &(_, _, stem, _))| (0..SEGMENTS).map(move |s| ((i * SEGMENTS + s) as u16, format!("music/{stem}{}.ogg", s + 1)))).collect()
}
