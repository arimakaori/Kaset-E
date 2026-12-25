//! Modul parsing dan manipulasi berkas lirik LRC (FEATURES-V3 §4 L1).
//!
//! Spesifikasi:
//! - Format timestamp `[mm:ss.xx]` (perseratus detik) atau `[mm:ss.xxx]` (milidetik).
//! - Mendukung multi-timestamp per baris (mis. `[00:12.00][00:24.00] lirik sama`).
//! - Mendukung tag `[offset: +/-ms]`.
//! - Baris kosong tetap dijaga atau dibersihkan secara rapi.
//! - Mengabaikan tag metadata ID3/LRC (`[ti:]`, `[ar:]`, `[al:]`, `[by:]`, dll.).
//! - Urut berdasarkan waktu `time_ms` menaik.
//! - Deteksi lirik tanpa timestamp -> ditandai sebagai non-sinkron (`is_synced = false`).
//! - Pencarian baris aktif dengan algoritma binary search $O(\log n)$ dengan offset.

use serde::{Deserialize, Serialize};

/// Satu baris lirik yang telah diparsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LyricLine {
    /// Waktu mulai baris dalam milidetik dari awal lagu.
    /// Bernilai 0 untuk lirik non-sinkron.
    pub time_ms: i64,
    /// Teks baris lirik asli.
    pub text: String,
    /// Romanisasi opsional (L6) jika teks mengandung aksara CJK.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub romanized: Option<String>,
}

/// Representasi struktur lirik yang telah diparsing.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ParsedLyrics {
    /// Apakah lirik memiliki timestamp sinkron atau sekadar teks biasa.
    pub is_synced: bool,
    /// Offset bawaan dari berkas LRC dalam milidetik (dari tag `[offset:...]`).
    pub file_offset_ms: i64,
    /// Daftar baris lirik, terurut berdasarkan waktu menaik jika tersinkron.
    pub lines: Vec<LyricLine>,
}

/// Pilihan baris untuk tampilan lirik ringkas dua baris (mini-player):
/// baris aktif + baris berikutnya.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct CompactLines {
    /// Baris aktif yang punya teks; `None` bila belum mulai/teks kosong.
    pub active: Option<usize>,
    /// Baris berikutnya yang punya teks setelah posisi aktif.
    pub next: Option<usize>,
}

impl ParsedLyrics {
    /// Mencari indeks baris lirik aktif untuk `current_pos_ms` tertentu
    /// dengan memperhitungkan `user_offset_ms` tambahan.
    ///
    /// Menggunakan binary search $O(\log n)$.
    /// Mengembalikan `None` jika belum mencapai baris pertama atau lirik kosong.
    pub fn active_index(&self, current_pos_ms: i64, user_offset_ms: i64) -> Option<usize> {
        if !self.is_synced || self.lines.is_empty() {
            return None;
        }

        // Posisi efektif lagu terhadap lirik:
        // Jika offset positif (+100ms), lirik ditampilkan lebih awal (efektif waktu bertambah).
        let effective_ms = current_pos_ms + self.file_offset_ms + user_offset_ms;

        // Jika waktu efektif masih sebelum baris pertama
        if effective_ms < self.lines[0].time_ms {
            return None;
        }

        // Binary search untuk menemukan baris terakhir dengan `time_ms <= effective_ms`
        // `partition_point` mencari elemen pertama di mana predikat bernilai false.
        let idx = self
            .lines
            .partition_point(|line| line.time_ms <= effective_ms);
        if idx > 0 {
            Some(idx - 1)
        } else {
            None
        }
    }

    /// Pilih baris aktif dan berikutnya untuk strip lirik ringkas.
    ///
    /// - Lirik tidak tersinkron/kosong: keduanya `None` (tidak memalsukan posisi).
    /// - Baris berteks kosong (mis. penanda instrumental) dilewati: `active`
    ///   mundur ke baris berteks terakhir, `next` maju ke baris berteks berikutnya.
    /// - Sebelum baris pertama: `active` `None`, `next` baris berteks pertama.
    pub fn compact_lines(&self, current_pos_ms: i64, user_offset_ms: i64) -> CompactLines {
        if !self.is_synced || self.lines.is_empty() {
            return CompactLines::default();
        }
        let isi = |i: usize| !self.lines[i].text.trim().is_empty();
        let pos = self.active_index(current_pos_ms, user_offset_ms);
        let active = match pos {
            Some(i) if isi(i) => Some(i),
            Some(i) => (0..i).rev().find(|&j| isi(j)),
            None => None,
        };
        let next = match pos {
            Some(i) => ((i + 1)..self.lines.len()).find(|&j| isi(j)),
            None => (0..self.lines.len()).find(|&j| isi(j)),
        };
        CompactLines { active, next }
    }
}

/// Parse string teks/LRC menjadi `ParsedLyrics`.
///
/// Mendukung BOM UTF-8 (\u{FEFF}), berbagai variasi line-break (\r\n, \n, \r),
/// tag metadata, baris kosong, dan multi-timestamp.
pub fn parse_lrc(input: &str) -> ParsedLyrics {
    // Bersihkan UTF-8 BOM jika ada
    let clean_input = input.strip_prefix('\u{feff}').unwrap_or(input);

    let mut file_offset_ms: i64 = 0;
    let mut timed_lines: Vec<LyricLine> = Vec::new();
    let mut raw_lines: Vec<String> = Vec::new();
    let mut has_any_timestamp = false;

    for raw_line in clean_input.lines() {
        let line = raw_line.trim_end();
        if line.is_empty() {
            continue;
        }

        // Cek tag offset: [offset:+/-1000]
        if let Some(offset_val) = try_parse_offset_tag(line) {
            file_offset_ms = offset_val;
            continue;
        }

        // Cek tag metadata umum seperti [ti:...], [ar:...], dll.
        if is_metadata_tag(line) {
            continue;
        }

        // Ekstrak semua timestamp di baris ini
        let (timestamps, text) = extract_timestamps_and_text(line);

        if !timestamps.is_empty() {
            has_any_timestamp = true;
            for time_ms in timestamps {
                timed_lines.push(LyricLine {
                    time_ms,
                    text: text.to_string(),
                    romanized: None,
                });
            }
        } else {
            raw_lines.push(line.trim().to_string());
        }
    }

    // Deteksi skrip CJK dan isi romanisasi otomatis jika ada aksara CJK (§4 L6)
    let sample_text = if !timed_lines.is_empty() {
        timed_lines
            .iter()
            .map(|l| l.text.as_str())
            .collect::<Vec<_>>()
            .join(" ")
    } else {
        raw_lines.join(" ")
    };
    let script = super::romanize::detect_script(&sample_text);

    if has_any_timestamp {
        // Urutkan baris berdasarkan waktu menaik
        timed_lines.sort_by_key(|l| l.time_ms);
        if script != super::romanize::CjkScript::None {
            for line in &mut timed_lines {
                line.romanized = super::romanize::romanize_line(&line.text, script);
            }
        }
        ParsedLyrics {
            is_synced: true,
            file_offset_ms,
            lines: timed_lines,
        }
    } else {
        // Lirik polos / non-sinkron
        let lines = raw_lines
            .into_iter()
            .map(|text| {
                let romanized = if script != super::romanize::CjkScript::None {
                    super::romanize::romanize_line(&text, script)
                } else {
                    None
                };
                LyricLine {
                    time_ms: 0,
                    text,
                    romanized,
                }
            })
            .collect();
        ParsedLyrics {
            is_synced: false,
            file_offset_ms: 0,
            lines,
        }
    }
}

/// Mengekstrak semua tag timestamp seperti `[mm:ss.xx]` atau `[mm:ss.xxx]`
/// di awal atau di dalam baris, dan mengembalikan `(Vec<time_ms>, sisa_teks)`.
fn extract_timestamps_and_text(line: &str) -> (Vec<i64>, String) {
    let mut timestamps = Vec::new();
    let mut remainder = line;

    // Banyak lirik menaruh tag timestamp di awal secara bertumpuk: [00:10.00][00:20.00]Halo
    while let Some(start_bracket) = remainder.find('[') {
        if start_bracket != 0
            && remainder[..start_bracket]
                .chars()
                .any(|c| !c.is_whitespace())
        {
            // Jika ada teks non-spasi sebelum tanda '[', maka ini bukan tag header baris murni,
            // tapi kita tetap bisa cek apakah itu timestamp inline atau lirik biasa.
            // Sesuai standar LRC umum baris, kita hanya ambil timestamp di awal.
            break;
        }

        if let Some(end_bracket) = remainder[start_bracket..].find(']') {
            let actual_end = start_bracket + end_bracket;
            let tag_content = &remainder[start_bracket + 1..actual_end];

            if let Some(ms) = parse_timestamp_tag(tag_content) {
                timestamps.push(ms);
                remainder = &remainder[actual_end + 1..];
            } else {
                // Bukan timestamp yang valid (mis. [ti:judul] atau [custom])
                break;
            }
        } else {
            break;
        }
    }

    (timestamps, remainder.trim().to_string())
}

/// Parse isi tag `mm:ss.xx` atau `mm:ss.xxx` menjadi milidetik.
fn parse_timestamp_tag(tag: &str) -> Option<i64> {
    let trimmed = tag.trim();
    let (minutes_str, rest) = trimmed.split_once(':')?;

    let minutes: i64 = minutes_str.parse().ok()?;
    if minutes < 0 {
        return None;
    }

    // `rest` bisa berupa `ss.xx`, `ss.xxx`, atau sekadar `ss`
    let (seconds, ms) = if let Some((sec_str, frac_str)) = rest.split_once('.') {
        let sec: i64 = sec_str.parse().ok()?;
        let frac_len = frac_str.len();
        let frac_val: i64 = frac_str.parse().ok()?;

        let millis = match frac_len {
            1 => frac_val * 100,
            2 => frac_val * 10, // format standar [mm:ss.xx] (centiseconds)
            3 => frac_val,      // format milidetik [mm:ss.xxx]
            _ => {
                // Jika lebih dari 3 digit, ambil 3 digit pertama
                let first_three = &frac_str[..3];
                first_three.parse::<i64>().unwrap_or(0)
            }
        };
        (sec, millis)
    } else {
        let sec: i64 = rest.parse().ok()?;
        (sec, 0)
    };

    if !(0..60).contains(&seconds) || !(0..1000).contains(&ms) {
        return None;
    }

    Some((minutes * 60 + seconds) * 1000 + ms)
}

/// Cek dan ekstrak tag `[offset:+/-1000]`
fn try_parse_offset_tag(line: &str) -> Option<i64> {
    let trimmed = line.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return None;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    let (key, val) = inner.split_once(':')?;
    if key.trim().eq_ignore_ascii_case("offset") {
        val.trim().parse::<i64>().ok()
    } else {
        None
    }
}

/// Deteksi apakah baris merupakan tag metadata yang diabaikan (ti, ar, al, by, length, dll.).
fn is_metadata_tag(line: &str) -> bool {
    let trimmed = line.trim();
    if !trimmed.starts_with('[') || !trimmed.ends_with(']') {
        return false;
    }
    let inner = &trimmed[1..trimmed.len() - 1];
    if let Some((key, _)) = inner.split_once(':') {
        let k = key.trim().to_ascii_lowercase();
        matches!(
            k.as_str(),
            "ti" | "ar" | "al" | "by" | "re" | "ve" | "length" | "creator" | "tool"
        )
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_parse_simple_lrc() {
        let lrc = r#"
[ti:Sample Title]
[ar:Sample Artist]
[00:01.50]Line 1
[00:04.200]Line 2
[00:07.00]Line 3
"#;
        let parsed = parse_lrc(lrc);
        assert!(parsed.is_synced);
        assert_eq!(parsed.file_offset_ms, 0);
        assert_eq!(parsed.lines.len(), 3);
        assert_eq!(parsed.lines[0].time_ms, 1500);
        assert_eq!(parsed.lines[0].text, "Line 1");
        assert_eq!(parsed.lines[1].time_ms, 4200);
        assert_eq!(parsed.lines[1].text, "Line 2");
        assert_eq!(parsed.lines[2].time_ms, 7000);
        assert_eq!(parsed.lines[2].text, "Line 3");
    }

    #[test]
    fn test_parse_multi_timestamp() {
        let lrc = "[00:02.00][00:05.00]Repeated chorus";
        let parsed = parse_lrc(lrc);
        assert!(parsed.is_synced);
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].time_ms, 2000);
        assert_eq!(parsed.lines[0].text, "Repeated chorus");
        assert_eq!(parsed.lines[1].time_ms, 5000);
        assert_eq!(parsed.lines[1].text, "Repeated chorus");
    }

    #[test]
    fn test_parse_offset_and_bom() {
        let lrc = "\u{feff}[offset:+500]\n[00:03.00]Intro";
        let parsed = parse_lrc(lrc);
        assert!(parsed.is_synced);
        assert_eq!(parsed.file_offset_ms, 500);
        assert_eq!(parsed.lines.len(), 1);
        assert_eq!(parsed.lines[0].time_ms, 3000);
    }

    #[test]
    fn test_parse_unsynced_plain_text() {
        let lrc = "Baris pertama tanpa waktu\nBaris kedua juga teks polos";
        let parsed = parse_lrc(lrc);
        assert!(!parsed.is_synced);
        assert_eq!(parsed.lines.len(), 2);
        assert_eq!(parsed.lines[0].time_ms, 0);
        assert_eq!(parsed.lines[0].text, "Baris pertama tanpa waktu");
    }

    #[test]
    fn test_active_index_binary_search() {
        let lrc = r#"
[00:02.00]Line 1 (2s)
[00:05.00]Line 2 (5s)
[00:09.00]Line 3 (9s)
"#;
        let parsed = parse_lrc(lrc);
        assert_eq!(parsed.active_index(1000, 0), None);
        assert_eq!(parsed.active_index(2000, 0), Some(0));
        assert_eq!(parsed.active_index(3500, 0), Some(0));
        assert_eq!(parsed.active_index(5000, 0), Some(1));
        assert_eq!(parsed.active_index(8999, 0), Some(1));
        assert_eq!(parsed.active_index(9000, 0), Some(2));
        assert_eq!(parsed.active_index(15000, 0), Some(2));

        // Dengan offset pengguna +1000ms (+1 detik lebih maju)
        assert_eq!(parsed.active_index(1000, 1000), Some(0)); // 1000 + 1000 = 2000ms
    }

    #[test]
    fn test_compact_lines_bounds_and_offset() {
        let lrc = "[00:02.00]Line 1\n[00:05.00]Line 2\n[00:09.00]Line 3";
        let parsed = parse_lrc(lrc);

        // Sebelum baris pertama: belum ada aktif, berikutnya baris pertama.
        assert_eq!(
            parsed.compact_lines(1000, 0),
            CompactLines {
                active: None,
                next: Some(0)
            }
        );
        // Tepat di batas baris.
        assert_eq!(
            parsed.compact_lines(2000, 0),
            CompactLines {
                active: Some(0),
                next: Some(1)
            }
        );
        assert_eq!(
            parsed.compact_lines(5000, 0),
            CompactLines {
                active: Some(1),
                next: Some(2)
            }
        );
        // Baris terakhir: tidak ada berikutnya.
        assert_eq!(
            parsed.compact_lines(9000, 0),
            CompactLines {
                active: Some(2),
                next: None
            }
        );
        // Offset pengguna +1000ms memajukan lirik 1 detik.
        assert_eq!(
            parsed.compact_lines(1000, 1000),
            CompactLines {
                active: Some(0),
                next: Some(1)
            }
        );
        // Offset negatif menahan lirik.
        assert_eq!(
            parsed.compact_lines(2500, -1000),
            CompactLines {
                active: None,
                next: Some(0)
            }
        );
    }

    #[test]
    fn test_compact_lines_skips_blank_text() {
        // Baris bertimestamp tetapi teksnya kosong = jeda instrumental.
        let lrc = "[00:01.00]Intro\n[00:03.00]\n[00:05.00]   \n[00:07.00]Verse";
        let parsed = parse_lrc(lrc);
        assert!(parsed.is_synced);
        assert_eq!(parsed.lines.len(), 4);

        // Di baris kosong: aktif tetap baris berisi terakhir, berikutnya lewati kosong.
        assert_eq!(
            parsed.compact_lines(4000, 0),
            CompactLines {
                active: Some(0),
                next: Some(3)
            }
        );
        // Sebelum baris berisi pertama (baris pertama kosong).
        let leading_blank = parse_lrc("[00:01.00]\n[00:03.00]First");
        assert_eq!(
            leading_blank.compact_lines(2000, 0),
            CompactLines {
                active: None,
                next: Some(1)
            }
        );
        // Semua baris kosong: tidak ada yang ditampilkan.
        let all_blank = parse_lrc("[00:01.00]\n[00:03.00]   ");
        assert_eq!(all_blank.compact_lines(5000, 0), CompactLines::default());
    }

    #[test]
    fn test_compact_lines_unsynced_and_offset_tag() {
        // Lirik polos non-sinkron tidak boleh dianggap punya baris aktif.
        let plain = parse_lrc("Baris satu\nBaris dua");
        assert_eq!(plain.compact_lines(10_000, 0), CompactLines::default());

        // Tag offset bawaan file ikut dihitung.
        let with_tag = parse_lrc("[offset:+1000]\n[00:05.00]A\n[00:07.00]B");
        // 4000 + 1000 = 5000 -> baris A aktif.
        assert_eq!(
            with_tag.compact_lines(4000, 0),
            CompactLines {
                active: Some(0),
                next: Some(1)
            }
        );
    }
}
