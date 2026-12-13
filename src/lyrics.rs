use crate::metadata::probe_json;
use id3::{Tag, frame::TimestampFormat};
use serde_json::Value;
use std::{fs, path::Path};

pub enum Lyrics {
    Synced(Vec<(f64, String)>),
    Unsynced { lines: Vec<String>, current: usize },
}

impl Lyrics {
    pub fn read(path: &Path, ffprobe: &str) -> Option<Self> {
        if let Ok(text) = fs::read_to_string(path.with_extension("lrc"))
            && let Some(lyrics) = Self::from_lrc(&text)
        {
            return Some(lyrics);
        }

        // ffprobe exposes text tags, but omits binary ID3 SYLT frames.
        let id3 = Tag::read_from_path(path).ok();
        if let Some(lyrics) = id3.as_ref().and_then(|tag| Self::from_id3(tag, None)) {
            return Some(lyrics);
        }
        let probe = probe_json(
            ffprobe,
            path,
            "format_tags:stream_tags:stream=codec_name,sample_rate",
        )
        .ok();
        if let Some(lyrics) = id3.as_ref().and_then(|tag| {
            let frame_rate = mpeg_frame_rate(&probe.as_ref()?["streams"][0])?;
            Self::from_id3(tag, Some(frame_rate))
        }) {
            return Some(lyrics);
        }
        let tags = probe.iter().flat_map(|data| {
            [
                data["format"]["tags"].as_object(),
                data["streams"][0]["tags"].as_object(),
            ]
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|(key, value)| Some((key.as_str(), value.as_str()?)))
        });
        tags.clone()
            .filter(|(key, _)| lyric_tag(key).is_some())
            .find_map(|(_, text)| Self::from_lrc(text))
            .or_else(|| {
                id3.as_ref()?
                    .lyrics()
                    .find_map(|frame| Self::from_lrc(&frame.text))
            })
            .or_else(|| {
                tags.filter(|(key, _)| lyric_tag(key) == Some(false))
                    .find_map(|(_, text)| Self::from_plain_text(text))
            })
            .or_else(|| {
                id3.as_ref()?
                    .lyrics()
                    .find_map(|frame| Self::from_plain_text(&frame.text))
            })
    }

    fn from_lrc(text: &str) -> Option<Self> {
        let mut lines = Vec::new();
        let mut offset = 0;
        for line in text.trim_start_matches('\u{feff}').lines() {
            let mut rest = line.trim();
            if let Some(value) = rest
                .strip_prefix("[offset:")
                .and_then(|s| s.strip_suffix(']'))
            {
                offset = value.trim().parse::<i64>().unwrap_or(offset);
                continue;
            }

            let mut timestamps = Vec::new();
            while let Some((tag, tail)) = rest.strip_prefix('[').and_then(|s| s.split_once(']')) {
                let Some(time) = timestamp(tag) else { break };
                timestamps.push(time);
                rest = tail;
            }
            if !timestamps.is_empty() {
                let text = strip_inline_timestamps(rest.trim());
                lines.extend(timestamps.into_iter().map(|time| (time, text.clone())));
            }
        }
        Self::synced(
            lines
                .into_iter()
                .map(|(time, text)| (time.saturating_add_signed(offset) as f64 / 1000., text))
                .collect(),
        )
    }

    fn from_id3(tag: &Tag, mpeg_frame_rate: Option<f64>) -> Option<Self> {
        tag.synchronised_lyrics().find_map(|frame| {
            let ticks_per_second = match frame.timestamp_format {
                TimestampFormat::Ms => 1000.,
                TimestampFormat::Mpeg => mpeg_frame_rate?,
            };
            let mut lines = Vec::new();
            if frame.content.iter().any(|(_, text)| text.contains('\n')) {
                // SYLT can timestamp individual syllables. Newlines delimit
                // display lines when the frame provides them.
                let mut line = String::new();
                let mut start = None;
                for (time, text) in &frame.content {
                    let time = f64::from(*time) / ticks_per_second;
                    for (i, part) in text.split('\n').enumerate() {
                        if i > 0
                            && let Some(start) = start.take()
                        {
                            lines.push((start, line.trim().to_owned()));
                            line.clear();
                        }
                        if !part.is_empty() {
                            start.get_or_insert(time);
                            line.push_str(part);
                        }
                    }
                }
                if let Some(start) = start {
                    lines.push((start, line.trim().to_owned()));
                }
            } else {
                lines.extend(frame.content.iter().map(|(time, text)| {
                    (f64::from(*time) / ticks_per_second, text.trim().to_owned())
                }));
            }
            Self::synced(lines)
        })
    }

    fn synced(mut lines: Vec<(f64, String)>) -> Option<Self> {
        if !lines.iter().any(|(_, text)| !text.is_empty()) {
            return None;
        }
        lines.sort_by(|(a, _), (b, _)| a.total_cmp(b));
        Some(Self::Synced(lines))
    }

    fn from_plain_text(text: &str) -> Option<Self> {
        let text = text.trim_start_matches('\u{feff}').trim();
        if text.is_empty() {
            return None;
        }
        let lines = text.lines().map(|line| line.trim().into()).collect();
        Some(Self::Unsynced { lines, current: 0 })
    }

    pub fn reset(&mut self) {
        if let Self::Unsynced { current, .. } = self {
            *current = 0;
        }
    }

    pub fn step(&mut self, position: f64, next: bool) -> Option<f64> {
        match self {
            Self::Synced(lines) => {
                let after = lines.partition_point(|(time, _)| *time <= position);
                let target = if next {
                    Some(after)
                } else {
                    after.checked_sub(2)
                };
                Some(lines.get(target?)?.0)
            }
            Self::Unsynced { lines, current } => {
                *current = if next {
                    (*current + 1).min(lines.len() - 1)
                } else {
                    current.saturating_sub(1)
                };
                None
            }
        }
    }

    pub fn visible_lines(&self, position: f64) -> [&str; 4] {
        let current = match self {
            Self::Synced(lines) => {
                lines.partition_point(|(time, _)| *time <= position) as isize - 1
            }
            Self::Unsynced { current, .. } => *current as isize,
        };
        [-1, 0, 1, 2].map(|offset| {
            let Ok(index) = usize::try_from(current + offset) else {
                return "";
            };
            match self {
                Self::Synced(lines) => lines.get(index).map(|(_, text)| text.as_str()),
                Self::Unsynced { lines, .. } => lines.get(index).map(String::as_str),
            }
            .unwrap_or_default()
        })
    }
}

/// A synced-only tag returns true. General lyrics tags may contain either format.
fn lyric_tag(key: &str) -> Option<bool> {
    let normalized = key.to_ascii_lowercase().replace([' ', '_', '-'], "");
    match normalized.as_str() {
        "syncedlyrics" | "synchedlyrics" | "synchronizedlyrics" | "synchronisedlyrics" | "sylt" => {
            Some(true)
        }
        "lyrics"
        | "unsyncedlyrics"
        | "unsynchedlyrics"
        | "unsynchronizedlyrics"
        | "unsynchronisedlyrics"
        | "uslt" => Some(false),
        _ if key.to_ascii_lowercase().starts_with("lyrics-") => Some(false),
        _ => None,
    }
}

fn mpeg_frame_rate(stream: &Value) -> Option<f64> {
    let sample_rate = stream["sample_rate"].as_str()?.parse::<u32>().ok()?;
    let samples = match stream["codec_name"].as_str()? {
        "mp1" => 384.,
        "mp2" => 1152.,
        "mp3" if sample_rate >= 32000 => 1152.,
        "mp3" => 576.,
        _ => return None,
    };
    (sample_rate > 0).then(|| f64::from(sample_rate) / samples)
}

fn timestamp(tag: &str) -> Option<u64> {
    let (minutes, rest) = tag.split_once(':')?;
    let (seconds, fraction) = rest.split_once(['.', ':']).unwrap_or((rest, ""));
    let minutes = minutes.parse::<u64>().ok()?;
    let seconds = seconds.parse::<u64>().ok().filter(|&s| s < 60)?;
    if !fraction.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let millis = fraction
        .bytes()
        .take(3)
        .zip([100, 10, 1])
        .map(|(digit, place)| u64::from(digit - b'0') * place)
        .sum::<u64>();
    minutes
        .checked_mul(60_000)?
        .checked_add(seconds * 1000 + millis)
}

fn strip_inline_timestamps(mut text: &str) -> String {
    let mut line = String::new();
    while let Some((prefix, tail)) = text.split_once('<') {
        line.push_str(prefix);
        if let Some((tag, rest)) = tail.split_once('>')
            && timestamp(tag).is_some()
        {
            text = rest;
        } else {
            line.push('<');
            text = tail;
        }
    }
    line.push_str(text);
    line.trim().to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use id3::{
        TagLike, Version,
        frame::{Lyrics as Id3Lyrics, SynchronisedLyrics, SynchronisedLyricsType},
    };

    #[test]
    fn synced_lines_follow_position_and_seek_to_adjacent_timestamps() {
        let mut lyrics = Lyrics::from_lrc(
            "\u{feff}[ti:Track]\n[00:04.25]Fourth\n[00:01.00][00:03.0]First\n\
             [00:02.000]<00:02.000>Sec<00:02.150>ond\n[offset:+250]",
        )
        .unwrap();
        assert_eq!(lyrics.visible_lines(0.), ["", "", "First", "Second"]);
        assert_eq!(lyrics.visible_lines(1.25), ["", "First", "Second", "First"]);
        assert_eq!(lyrics.visible_lines(4.5), ["First", "Fourth", "", ""]);
        assert_eq!(
            lyrics.visible_lines(2.25),
            ["First", "Second", "First", "Fourth"]
        );
        assert_eq!(lyrics.step(2.25, false), Some(1.25));
        assert_eq!(lyrics.step(2.25, true), Some(3.25));
        assert_eq!(lyrics.step(4.5, true), None);
        assert!(Lyrics::from_lrc("[ti:Track]\n[00:01.00]").is_none());
    }

    #[test]
    fn plain_lines_move_independently_of_playback_and_stop_at_the_ends() {
        let mut lyrics = Lyrics::from_plain_text("One\r\nTwo\r\nThree\r\nFour").unwrap();
        assert_eq!(lyrics.visible_lines(19.), ["", "One", "Two", "Three"]);
        assert_eq!(lyrics.step(19., false), None);
        assert_eq!(lyrics.visible_lines(19.), ["", "One", "Two", "Three"]);
        for _ in 0..5 {
            assert_eq!(lyrics.step(19., true), None);
        }
        assert_eq!(lyrics.visible_lines(0.), ["Three", "Four", "", ""]);
        lyrics.step(0., false);
        assert_eq!(lyrics.visible_lines(0.), ["Two", "Three", "Four", ""]);
        lyrics.reset();
        assert_eq!(lyrics.visible_lines(0.), ["", "One", "Two", "Three"]);
    }

    #[test]
    fn source_order_prefers_valid_lrc_then_id3_synced_then_plain() {
        let dir = tempfile::tempdir().unwrap();
        let track = dir.path().join("track.mp3");
        let sidecar = track.with_extension("lrc");
        let mut tag = Tag::new();
        tag.add_frame(Id3Lyrics {
            lang: "eng".into(),
            description: String::new(),
            text: "Plain first\nPlain second".into(),
        });
        tag.add_frame(SynchronisedLyrics {
            lang: "eng".into(),
            description: String::new(),
            timestamp_format: TimestampFormat::Ms,
            content_type: SynchronisedLyricsType::Lyrics,
            content: vec![
                (1000, "Embed".into()),
                (1100, "ded first".into()),
                (1500, "\nEmbedded second".into()),
            ],
        });
        tag.write_to(fs::File::create(&track).unwrap(), Version::Id3v24)
            .unwrap();

        fs::write(&sidecar, "[00:01.00]Sidecar first").unwrap();
        let lyrics = Lyrics::read(&track, "no-ffprobe").unwrap();
        assert_eq!(lyrics.visible_lines(1.)[1], "Sidecar first");

        fs::write(&sidecar, "[ti:Empty sidecar]").unwrap();
        let lyrics = Lyrics::read(&track, "no-ffprobe").unwrap();
        assert_eq!(
            lyrics.visible_lines(1.),
            ["", "Embedded first", "Embedded second", ""]
        );

        tag.remove("SYLT");
        tag.write_to(fs::File::create(&track).unwrap(), Version::Id3v24)
            .unwrap();
        let lyrics = Lyrics::read(&track, "no-ffprobe").unwrap();
        assert_eq!(
            lyrics.visible_lines(0.),
            ["", "Plain first", "Plain second", ""]
        );
    }

    #[test]
    #[ignore = "requires ffmpeg and ffprobe"]
    fn ffprobe_reads_large_lyrics_tags_and_prefers_embedded_timestamps() {
        let dir = tempfile::tempdir().unwrap();
        let track = dir.path().join("track.flac");
        let plain = format!("LYRICS=Plain first\n{}", "Plain second\n".repeat(6000));
        for synced in [true, false] {
            let mut ffmpeg = std::process::Command::new("ffmpeg");
            ffmpeg.args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "sine=duration=0.1",
                "-metadata",
                &plain,
            ]);
            if synced {
                ffmpeg.args([
                    "-metadata",
                    "SYNCEDLYRICS=[00:00.01]Timed first\n[00:00.02]Timed second",
                ]);
            }
            assert!(ffmpeg.arg(&track).status().unwrap().success());
            let lyrics = Lyrics::read(&track, "ffprobe").unwrap();
            let current = lyrics.visible_lines(0.01)[1];
            assert_eq!(current, if synced { "Timed first" } else { "Plain first" });
        }
    }
}
