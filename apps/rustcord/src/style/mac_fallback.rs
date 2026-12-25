//! Ask Core Text which face would draw a missing character. The normal
//! RustCord fonts, including locale-specific CJK faces, always get first pick.

use super::FontData;
use objc2_core_foundation::{CFRange, CFRetained, CFString, CFType, CFURL};
use std::ptr::NonNull;

#[link(name = "CoreText", kind = "framework")]
unsafe extern "C" {
    static kCTFontURLAttribute: &'static CFString;
    fn CTFontCreateWithName(name: &CFString, size: f64, matrix: *const std::ffi::c_void) -> *mut CFType;
    fn CTFontCreateForString(font: &CFType, string: &CFString, range: CFRange) -> *mut CFType;
    fn CTFontCopyAttribute(font: &CFType, attribute: &CFString) -> *mut CFType;
    fn CTFontCopyPostScriptName(font: &CFType) -> *mut CFString;
}

pub(super) fn resolve(c: char) -> Option<FontData> {
    if c.is_control() {
        return None;
    }
    let text = CFString::from_str(c.encode_utf8(&mut [0; 4]));
    let range = CFRange { location: 0, length: c.len_utf16() as isize };
    // SAFETY: both font references are CTFonts. The range covers the
    // complete UTF-16 string, including both halves of a surrogate pair.
    // Each Create/Copy result transfers one retain to CFRetained.
    let (url, name) = unsafe {
        let base = CFRetained::from_raw(NonNull::new(CTFontCreateWithName(&CFString::from_str("Helvetica"), 14.0, std::ptr::null()))?);
        let font = CFRetained::from_raw(NonNull::new(CTFontCreateForString(&base, &text, range))?);
        let url = CFRetained::from_raw(NonNull::new(CTFontCopyAttribute(&font, kCTFontURLAttribute))?).downcast::<CFURL>().ok()?;
        let name = CFRetained::from_raw(NonNull::new(CTFontCopyPostScriptName(&font))?);
        (url, name.to_string())
    };
    // LastResort draws a box for any character. Colour emoji are pictures
    // in RustCord and have no outlines for the text rasteriser.
    if name.starts_with("LastResort") || name.starts_with("AppleColorEmoji") {
        return None;
    }
    let path = url.to_file_path()?;
    let mut data = if path.starts_with("/System/Library/Fonts") {
        super::font_file(path)?
    } else {
        // User-installed files can change while the app is running.
        FontData::from_owned(std::fs::read(path).ok()?)
    };
    let count = ttf_parser::fonts_in_collection(&data.font).unwrap_or(1);
    data.index = (0..count).find(|&index| {
        let Ok(face) = ttf_parser::Face::parse(&data.font, index) else { return false };
        face.glyph_index(c).is_some() && (count == 1 || face.names().into_iter().any(|n| {
            // PostScript names are ASCII. Menlo and Helvetica store only
            // the Macintosh record, which to_string() skips.
            n.name_id == ttf_parser::name_id::POST_SCRIPT_NAME
                && (n.name == name.as_bytes() || n.to_string().as_deref() == Some(name.as_str()))
        }))
    })?;
    Some(data)
}
