//! Match compact labels to the embedded Geist faces, in logical pixels.
use super::*;
use std::sync::LazyLock;
use ttf_parser::Face;
use unicode_segmentation::UnicodeSegmentation;

fn face(font: Font) -> &'static Face<'static> {
    static REGULAR: LazyLock<Face> = LazyLock::new(|| Face::parse(GEIST, 0).unwrap());
    static SEMI: LazyLock<Face> = LazyLock::new(|| Face::parse(GEIST_SEMIBOLD, 0).unwrap());
    static BOLD: LazyLock<Face> = LazyLock::new(|| Face::parse(GEIST_BOLD, 0).unwrap());
    if font == DISPLAY {
        &BOLD
    } else if font == SEMIBOLD {
        &SEMI
    } else {
        &REGULAR
    }
}

pub(super) fn measure(s: &str, size: f32, font: Font) -> f32 {
    let face = face(font);
    let em = face.units_per_em();
    let advance = |ch| {
        face.glyph_index(ch)
            .and_then(|id| face.glyph_hor_advance(id))
            .unwrap_or(em)
    };
    s.chars().map(|ch| f32::from(advance(ch))).sum::<f32>() * size / f32::from(em)
}

pub(super) fn single_line(label: &str, width: f32, size: f32, font: Font) -> String {
    let label = label.split_whitespace().collect::<Vec<_>>().join(" ");
    // Allow rounding at fractional desktop zoom levels.
    let width = width - 2.;
    if measure(&label, size, font) <= width {
        return label;
    }
    let mut room = width - measure("…", size, font);
    let mut result = String::new();
    for cluster in label.graphemes(true) {
        room -= measure(cluster, size, font);
        if room < 0. {
            break;
        }
        result.push_str(cluster);
    }
    format!("{}…", result.trim_end())
}
