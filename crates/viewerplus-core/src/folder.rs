// SPDX-License-Identifier: GPL-3.0-or-later
// Copyright (C) 2026 ViewerPlus contributors

//! Finding the other images in the folder of the opened file.

use std::path::{Path, PathBuf};

/// File extensions ViewerPlus opens (lower case). RAW extensions are in
/// [`crate::raw::RAW_EXTENSIONS`].
pub const SUPPORTED_EXTENSIONS: &[&str] = &[
    "jpg", "jpeg", "jfif", "png", "apng", "gif", "webp", "bmp", "tif", "tiff", "ico", "tga", "qoi", "pbm",
    "pgm", "ppm", "pnm", "pam", "avif", "jxl", "svg", "svgz", "heic", "heif", "hif",
];

pub fn is_supported(path: &Path) -> bool {
    crate::raw::is_raw(path)
        || path
            .extension()
            .and_then(|e| e.to_str())
            .is_some_and(|e| SUPPORTED_EXTENSIONS.contains(&e.to_ascii_lowercase().as_str()))
}

/// Returns the supported images in the folder of `file`, sorted the way a
/// person expects ("2.jpg" before "10.jpg"), and the index of `file` in it.
pub fn sibling_images(file: &Path) -> (Vec<PathBuf>, usize) {
    let files = list_folder(&folder_of(file));
    match position_in(&files, file) {
        Some(index) => (files, index),
        None => (vec![file.to_path_buf()], 0),
    }
}

/// The folder a file is in ("." for a bare file name).
pub fn folder_of(file: &Path) -> PathBuf {
    match file.parent() {
        Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
        _ => PathBuf::from("."),
    }
}

/// Supported images in `dir`, in natural order.
pub fn list_folder(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map(|entries| {
            entries
                .filter_map(Result::ok)
                .filter(|e| e.file_type().is_ok_and(|t| t.is_file() || t.is_symlink()))
                .map(|e| e.path())
                .filter(|p| is_supported(p))
                .collect()
        })
        .unwrap_or_default();
    files.sort_by(|a, b| natural_cmp(&file_name(a), &file_name(b)));
    files
}

/// Index of `file` in `files`, comparing file names.
pub fn position_in(files: &[PathBuf], file: &Path) -> Option<usize> {
    let wanted = file_name(file);
    files.iter().position(|p| file_name(p) == wanted)
}

/// Where `file` would sit in `files` by natural order (for a deleted file).
pub fn insertion_point(files: &[PathBuf], file: &Path) -> usize {
    let wanted = file_name(file);
    files.partition_point(|p| natural_cmp(&file_name(p), &wanted) == std::cmp::Ordering::Less)
}

fn file_name(p: &Path) -> String {
    p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default()
}

/// Case-insensitive comparison that orders runs of digits by their value.
pub fn natural_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    use std::cmp::Ordering;
    let (mut a, mut b) = (a.chars().peekable(), b.chars().peekable());
    loop {
        match (a.peek().copied(), b.peek().copied()) {
            (None, None) => return Ordering::Equal,
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(x), Some(y)) if x.is_ascii_digit() && y.is_ascii_digit() => {
                let na = take_number(&mut a);
                let nb = take_number(&mut b);
                let ord = na
                    .trim_start_matches('0')
                    .len()
                    .cmp(&nb.trim_start_matches('0').len())
                    .then_with(|| na.trim_start_matches('0').cmp(nb.trim_start_matches('0')));
                if ord != Ordering::Equal {
                    return ord;
                }
            }
            (Some(x), Some(y)) => {
                let ord = x.to_lowercase().cmp(y.to_lowercase());
                if ord != Ordering::Equal {
                    return ord;
                }
                a.next();
                b.next();
            }
        }
    }
}

fn take_number(it: &mut std::iter::Peekable<std::str::Chars<'_>>) -> String {
    let mut s = String::new();
    while let Some(c) = it.peek().copied().filter(char::is_ascii_digit) {
        s.push(c);
        it.next();
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cmp::Ordering;

    #[test]
    fn natural_order() {
        let mut names = vec!["img10.png", "IMG2.png", "img1.png", "a.png", "img02b.png"];
        names.sort_by(|a, b| natural_cmp(a, b));
        assert_eq!(names, ["a.png", "img1.png", "IMG2.png", "img02b.png", "img10.png"]);
        assert_eq!(natural_cmp("x", "x"), Ordering::Equal);
    }

    #[test]
    fn listing_and_positions() {
        let dir = std::env::temp_dir().join(format!("viewerplus-folder-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["b10.png", "b2.png", "a.JPG", "notes.txt"] {
            std::fs::write(dir.join(name), b"x").unwrap();
        }
        let files = list_folder(&dir);
        let names: Vec<_> = files.iter().map(|p| file_name(p)).collect();
        assert_eq!(names, ["a.JPG", "b2.png", "b10.png"]);
        assert_eq!(position_in(&files, &dir.join("b10.png")), Some(2));
        assert_eq!(insertion_point(&files, &dir.join("b5.png")), 2);
        let (_, index) = sibling_images(&dir.join("b2.png"));
        assert_eq!(index, 1);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn supported_extensions_ignore_case() {
        assert!(is_supported(Path::new("photo.JPG")));
        assert!(is_supported(Path::new("사진.webp")));
        assert!(is_supported(Path::new("IMG_0001.DNG")));
        assert!(!is_supported(Path::new("notes.txt")));
        assert!(!is_supported(Path::new("noext")));
    }
}
