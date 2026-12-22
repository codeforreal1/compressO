// Modified by Longbridge for gpui-fast.
// Modified by Longbridge for gpui-fast.
//! Fonts whose traits CoreText can't read.
//!
//! font-kit reads a font's weight, width, slant and symbolic traits as
//! numbers and panics when one isn't. Upstream skips such a font when it
//! loads a family. On some Macs that is every font of the families on disk
//! (Menlo, Helvetica, Arial, each face of each) while the system UI font
//! reads fine, so a family of them loaded as no fonts, and text asking for
//! one had nothing to draw with.
//!
//! Such a font is now kept (upstream still logs it), its traits taken as
//! regular wherever they're read: it draws as itself, and the family's faces
//! can't be told apart by weight or style.

use core_foundation::{number::CFNumber, string::CFStringRef};
use core_text::font_descriptor::{
    kCTFontSlantTrait, kCTFontSymbolicTrait, kCTFontWeightTrait, kCTFontWidthTrait,
};
use font_kit::{font::Font, properties::Properties};

/// Whether CoreText gives each of `font`'s traits as a number.
pub(crate) fn readable(font: &Font) -> bool {
    let traits = font.native_font().all_traits();
    let keys: [CFStringRef; 4] = unsafe {
        [
            kCTFontSymbolicTrait,
            kCTFontWidthTrait,
            kCTFontWeightTrait,
            kCTFontSlantTrait,
        ]
    };
    keys.into_iter().all(|key| {
        traits
            .find(key)
            .is_some_and(|value| value.downcast::<CFNumber>().is_some())
    })
}

/// `font`'s properties, or regular ones when its traits can't be read.
pub(crate) fn properties(font: &Font) -> Properties {
    if readable(font) {
        font.properties()
    } else {
        Properties::default()
    }
}
