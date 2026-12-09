//! MP3 encoding (LAME, CBR mono, quality 2, as `lameenc` in the Python app) and
//! ID3v2.3 tags with CHAP/CTOC chapter marks (as mutagen wrote them).

use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use id3::{
    frame::{Chapter, Comment, Content, Frame, Picture, PictureType, TableOfContents},
    Tag, TagLike, Version,
};
use mp3lame_encoder::{max_required_buffer_size, Bitrate, Builder, Encoder, FlushGap, Mode, MonoPcm, Quality};

use super::to_pcm16;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Tags {
    pub title: String,
    pub album: String,
    pub artist: String,
    pub track: u32,
    pub track_count: u32,
    pub comment: String,
    /// (bytes, mime)
    pub cover: Option<(Vec<u8>, String)>,
    pub genre: String,
}

impl Tags {
    pub fn new(title: impl Into<String>) -> Self {
        Self { title: title.into(), genre: "Audiobook".into(), ..Default::default() }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ChapterMark {
    pub title: String,
    pub start_ms: u32,
    pub end_ms: u32,
}

fn bitrate(kbps: u32) -> Bitrate {
    match kbps {
        ..=48 => Bitrate::Kbps48,
        49..=64 => Bitrate::Kbps64,
        65..=80 => Bitrate::Kbps80,
        81..=96 => Bitrate::Kbps96,
        97..=112 => Bitrate::Kbps112,
        113..=128 => Bitrate::Kbps128,
        129..=160 => Bitrate::Kbps160,
        _ => Bitrate::Kbps192,
    }
}

fn lame_err(e: impl std::fmt::Display) -> std::io::Error {
    std::io::Error::other(format!("MP3 encoder: {e}"))
}

/// Streaming encoder: feed chunks, then `finish` to the destination atomically
/// (written to a temp file in the same folder, tagged, then renamed).
pub struct Mp3Writer {
    pub destination: PathBuf,
    pub sample_rate: u32,
    enc: Encoder,
    tmp: Option<tempfile::NamedTempFile>,
    buf: Vec<u8>,
    pub frames: u64,
}

impl Mp3Writer {
    pub fn new(destination: &Path, sample_rate: u32, bitrate_kbps: u32) -> std::io::Result<Self> {
        let mut b = Builder::new().ok_or_else(|| lame_err("init failed"))?;
        b.set_num_channels(1).map_err(lame_err)?;
        b.set_sample_rate(sample_rate).map_err(lame_err)?;
        b.set_brate(bitrate(bitrate_kbps)).map_err(lame_err)?;
        b.set_mode(Mode::Mono).map_err(lame_err)?;
        b.set_quality(Quality::NearBest).map_err(lame_err)?;
        b.set_to_write_vbr_tag(false).map_err(lame_err)?;
        let enc = b.build().map_err(lame_err)?;
        let parent = destination.parent().unwrap_or(Path::new("."));
        fs::create_dir_all(parent)?;
        let tmp = tempfile::Builder::new().prefix(".sarphat-").suffix(".mp3.part").tempfile_in(parent)?;
        Ok(Self {
            destination: destination.to_path_buf(),
            sample_rate,
            enc,
            tmp: Some(tmp),
            buf: Vec::new(),
            frames: 0,
        })
    }

    pub fn write(&mut self, samples: &[f32]) -> std::io::Result<()> {
        for chunk in samples.chunks(1 << 16) {
            let pcm: Vec<i16> = chunk.iter().map(|&s| to_pcm16(s)).collect();
            self.buf.clear();
            self.buf.reserve(max_required_buffer_size(pcm.len()));
            self.enc.encode_to_vec(MonoPcm(&pcm), &mut self.buf).map_err(lame_err)?;
            self.tmp.as_mut().unwrap().write_all(&self.buf)?;
            self.frames += chunk.len() as u64;
        }
        Ok(())
    }

    pub fn duration_ms(&self) -> u32 {
        (self.frames * 1000 / self.sample_rate as u64) as u32
    }

    pub fn finish(mut self, tags: Option<&Tags>, chapters: &[ChapterMark]) -> std::io::Result<PathBuf> {
        self.buf.clear();
        self.buf.reserve(7200 * 2);
        self.enc.flush_to_vec::<FlushGap>(&mut self.buf).map_err(lame_err)?;
        let mut tmp = self.tmp.take().unwrap();
        tmp.write_all(&self.buf)?;
        tmp.flush()?;
        if let Some(t) = tags {
            write_tags(tmp.path(), t, chapters)?;
        }
        #[cfg(unix)]
        {
            // NamedTempFile creates 0600; exported files are for sharing.
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(tmp.path(), fs::Permissions::from_mode(0o644))?;
        }
        tmp.persist(&self.destination).map_err(|e| e.error)?;
        Ok(self.destination.clone())
    }

    /// Drop the partial file.
    pub fn abort(mut self) {
        self.tmp.take();
    }
}

/// Encode a whole buffer to `destination` (`write_mp3`).
pub fn write_mp3(
    destination: &Path,
    samples: &[f32],
    sample_rate: u32,
    tags: Option<&Tags>,
    bitrate_kbps: u32,
    chapters: &[ChapterMark],
) -> std::io::Result<PathBuf> {
    let mut w = Mp3Writer::new(destination, sample_rate, bitrate_kbps)?;
    match w.write(samples) {
        Ok(()) => w.finish(tags, chapters),
        Err(e) => {
            w.abort();
            Err(e)
        }
    }
}

fn text(id: &str, s: &str) -> Frame {
    Frame::with_content(id, Content::Text(s.to_string()))
}

/// ID3v2.3 (UTF-16 text, so Burmese titles survive in every player).
pub fn write_tags(path: &Path, tags: &Tags, chapters: &[ChapterMark]) -> std::io::Result<()> {
    let mut id3 = Tag::new();
    id3.add_frame(text("TIT2", &tags.title));
    if !tags.album.is_empty() {
        id3.add_frame(text("TALB", &tags.album));
    }
    if !tags.artist.is_empty() {
        id3.add_frame(text("TPE1", &tags.artist));
    }
    if tags.track > 0 {
        let t =
            if tags.track_count > 0 { format!("{}/{}", tags.track, tags.track_count) } else { tags.track.to_string() };
        id3.add_frame(text("TRCK", &t));
    }
    id3.add_frame(text("TCON", &tags.genre));
    if !tags.comment.is_empty() {
        id3.add_frame(Comment { lang: "eng".into(), description: String::new(), text: tags.comment.clone() });
    }
    if let Some((data, mime)) = &tags.cover {
        id3.add_frame(Picture {
            mime_type: mime.clone(),
            picture_type: PictureType::CoverFront,
            description: "Cover".into(),
            data: data.clone(),
        });
    }
    if !chapters.is_empty() {
        let ids: Vec<String> = (0..chapters.len()).map(|i| format!("chp{i}")).collect();
        let toc_title = if tags.album.is_empty() { &tags.title } else { &tags.album };
        id3.add_frame(TableOfContents {
            element_id: "toc".into(),
            top_level: true,
            ordered: true,
            elements: ids.clone(),
            frames: vec![text("TIT2", toc_title)],
        });
        for (cid, ch) in ids.into_iter().zip(chapters) {
            id3.add_frame(Chapter {
                element_id: cid,
                start_time: ch.start_ms,
                end_time: ch.end_ms,
                start_offset: 0xFFFF_FFFF,
                end_offset: 0xFFFF_FFFF,
                frames: vec![text("TIT2", &ch.title)],
            });
        }
    }
    id3.write_to_path(path, Version::Id3v23).map_err(|e| std::io::Error::other(format!("ID3: {e}")))
}

/// `safe_file_name`: no path or shell-hostile characters, collapsed spaces,
/// no leading/trailing dots, at most `limit` characters.
pub fn safe_file_name(name: &str, limit: usize) -> String {
    let mut out = String::with_capacity(name.len());
    let mut pending_space = false;
    for c in name.chars() {
        let bad = matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' | '\n' | '\r' | '\t');
        if bad || sarphat_core::py::is_space(c) {
            pending_space = true;
        } else {
            if pending_space && !out.is_empty() {
                out.push(' ');
            }
            pending_space = false;
            out.push(c);
        }
    }
    let trimmed = out.trim_matches('.');
    let s: String = trimmed.chars().take(limit).collect();
    if s.is_empty() {
        "Untitled".into()
    } else {
        s
    }
}

/// "03 - Chapter Title.mp3" (zero-padded to the chapter count's width, min 2).
pub fn chapter_file_name(chapter: usize, total: usize, title: &str) -> String {
    let width = total.to_string().len().max(2);
    format!("{:0width$} - {}.mp3", chapter + 1, safe_file_name(title, 80))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names() {
        assert_eq!(chapter_file_name(2, 23, "A/B: \"C\""), "03 - A B C.mp3");
        assert_eq!(chapter_file_name(0, 150, "x"), "001 - x.mp3");
        assert_eq!(safe_file_name("  ..hi.  ", 80), "hi");
        assert_eq!(safe_file_name("???", 80), "Untitled");
    }

    #[test]
    fn mp3_tags_and_chapters() {
        let dir = tempfile::tempdir().unwrap();
        let mut tags = Tags::new("အခန်း ၁");
        tags.album = "စာအုပ်".into();
        tags.artist = "ဆရာ".into();
        (tags.track, tags.track_count) = (1, 3);
        tags.comment = "model".into();
        tags.cover = Some((b"\x89PNG".to_vec(), "image/png".into()));
        let marks = [
            ChapterMark { title: "A".into(), start_ms: 0, end_ms: 1000 },
            ChapterMark { title: "B".into(), start_ms: 1000, end_ms: 2000 },
        ];
        let p = write_mp3(&dir.path().join("x.mp3"), &vec![0.0; 48000], 24000, Some(&tags), 64, &marks).unwrap();
        let t = Tag::read_from_path(&p).unwrap();
        assert_eq!(t.title(), Some("အခန်း ၁"));
        assert_eq!(t.get("TRCK").and_then(|f| f.content().text()), Some("1/3"));
        assert_eq!(t.chapters().count(), 2);
        assert_eq!(t.tables_of_contents().count(), 1);
        assert_eq!(t.pictures().next().unwrap().mime_type, "image/png");
        // 2 s of 64 kbps audio plus the tag.
        let size = fs::metadata(&p).unwrap().len();
        assert!(size > 14_000 && size < 40_000, "{size}");
    }
}
