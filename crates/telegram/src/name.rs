//! The name a fetched file is saved under: no IO.

use crate::decide::{Incoming, Kind};
use jiff::tz::TimeZone;
use jiff::{Timestamp, fmt::strtime};

/// The name Telegram gave the file, made safe, or one made from the time it was sent, in `zone`.
pub fn name_of(incoming: &Incoming, zone: &TimeZone) -> String {
    let fallback = generated(incoming, zone);
    match &incoming.name {
        Some(name) => safe(name, &fallback),
        None => fallback,
    }
}

fn generated(incoming: &Incoming, zone: &TimeZone) -> String {
    let when = Timestamp::from_second(incoming.date)
        .ok()
        .and_then(|time| strtime::format("%Y-%m-%d %H.%M", zone.to_datetime(time)).ok())
        .unwrap_or_default();
    match incoming.kind {
        Kind::Photo => format!("Photo {when}.jpg"),
        Kind::Video => format!("Video {when}.mp4"),
        Kind::File => {
            let extension = incoming
                .mime_type
                .as_deref()
                .and_then(mime_guess::get_mime_extensions_str)
                .and_then(|extensions| extensions.first());
            match extension {
                Some(extension) => format!("File {when}.{extension}"),
                None => format!("File {when}"),
            }
        }
    }
}

/// Only the last component of the name, not hidden; the `fallback` when nothing is left.
fn safe(name: &str, fallback: &str) -> String {
    let last = name.rsplit(['/', '\\']).next().unwrap_or_default().trim();
    match last.strip_prefix('.') {
        _ if last.is_empty() => fallback.to_owned(),
        Some(rest) => match rest.trim_start_matches('.') {
            "" => fallback.to_owned(),
            rest => format!("_{rest}"),
        },
        None => last.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use googletest::prelude::*;

    fn incoming(kind: Kind, name: Option<&str>, mime_type: Option<&str>) -> Incoming {
        Incoming {
            kind,
            file_id: "x".to_owned(),
            name: name.map(str::to_owned),
            mime_type: mime_type.map(str::to_owned),
            // 2026-12-20 14:22:30 UTC
            date: 1_797_776_550,
            caption: None,
            album: None,
        }
    }

    #[gtest]
    fn a_name_is_only_its_last_component() {
        expect_eq!(safe("../../etc/passwd", "F"), "passwd");
        expect_eq!(safe("a\\b\\c.txt", "F"), "c.txt");
        expect_eq!(safe("..", "F"), "F");
        expect_eq!(safe("dir/", "F"), "F");
    }

    #[gtest]
    fn a_name_is_not_hidden() {
        expect_eq!(safe(".hidden", "F"), "_hidden");
        expect_eq!(safe("...", "F"), "F");
    }

    #[gtest]
    fn an_empty_name_is_the_generated_one() {
        let zone = TimeZone::UTC;

        expect_eq!(
            name_of(&incoming(Kind::File, Some("  "), None), &zone),
            "File 2026-12-20 14.22"
        );
    }

    #[gtest]
    fn a_photo_is_named_by_the_time_in_the_zone() {
        let photo = incoming(Kind::Photo, None, None);

        expect_eq!(name_of(&photo, &TimeZone::UTC), "Photo 2026-12-20 14.22.jpg");
        expect_eq!(
            name_of(&photo, &TimeZone::get("Asia/Tokyo").expect("a zone")),
            "Photo 2026-12-20 23.22.jpg"
        );
    }

    #[gtest]
    fn a_video_and_a_file_without_names_are_named_by_the_time() {
        let zone = TimeZone::UTC;

        expect_eq!(
            name_of(&incoming(Kind::Video, None, None), &zone),
            "Video 2026-12-20 14.22.mp4"
        );
        expect_eq!(
            name_of(&incoming(Kind::File, None, Some("application/pdf")), &zone),
            "File 2026-12-20 14.22.pdf"
        );
        expect_eq!(
            name_of(&incoming(Kind::File, None, None), &zone),
            "File 2026-12-20 14.22"
        );
    }
}
