//! NV12 stored losslessly as four bytes per atlas texel. Only the display
//! shader interprets these bytes. Still frames and editing stay on BGRA.
#[allow(dead_code)]
#[path = "../../../vendor/nv12.rs"]
mod layout;

use serde_json::Value;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub(crate) enum Matrix {
    Bt601 = layout::BT601,
    Bt709 = layout::BT709,
}

pub(crate) fn matrix(stream: &Value) -> Option<Matrix> {
    let tag = |key: &str| stream.get(key).and_then(Value::as_str);
    if !matches!(tag("pix_fmt"), Some("yuv420p" | "nv12"))
        || !matches!(tag("color_range"), None | Some("tv"))
        || !matches!(
            tag("color_transfer"),
            None | Some("bt709" | "smpte170m" | "bt470bg")
        )
        || !matches!(
            tag("color_primaries"),
            None | Some("bt709" | "smpte170m" | "bt470bg")
        )
    {
        return None;
    }
    match tag("color_space") {
        Some("bt709") => Some(Matrix::Bt709),
        // Match the default matrix used by swscale for untagged YUV.
        None | Some("smpte170m" | "bt470bg") => Some(Matrix::Bt601),
        _ => None,
    }
}

pub(super) fn dimensions(w: u32, h: u32) -> Option<(u32, u32)> {
    // A full row must contain an integral number of texels.
    (w > 0 && h > 0 && w % 4 == 0 && h % 2 == 0).then(|| (w / 4, h + h / 2))
}

pub(super) fn tag(image: &mut gpui_kit::RenderImage, matrix: Matrix) {
    image.id.0 |= (matrix as usize) << layout::SHIFT;
}

pub(crate) fn is_packed(image: &gpui_kit::RenderImage) -> bool {
    image.id.0 >> layout::SHIFT != 0
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn only_known_8bit_sdr_layouts_use_video_shader() {
        let mut info = json!({"pix_fmt":"yuv420p"});
        assert_eq!(matrix(&info), Some(Matrix::Bt601));
        info["color_space"] = json!("bt709");
        assert_eq!(matrix(&info), Some(Matrix::Bt709));
        for (key, val) in [
            ("pix_fmt", "yuv420p10le"),
            ("pix_fmt", "yuva420p"),
            ("pix_fmt", "gbrp"),
            ("pix_fmt", "yuv444p"),
            ("color_range", "pc"),
            ("color_space", "bt2020nc"),
            ("color_transfer", "smpte2084"),
            ("color_transfer", "arib-std-b67"),
        ] {
            let mut exceptional = info.clone();
            exceptional[key] = json!(val);
            assert_eq!(matrix(&exceptional), None);
        }
    }
    #[test]
    fn only_video_images_carry_a_matrix_tag() {
        for matrix in [Matrix::Bt601, Matrix::Bt709] {
            let mut image =
                gpui_kit::RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 3))]);
            let id = image.id.0;
            assert!(!is_packed(&image));
            tag(&mut image, matrix);
            assert!(is_packed(&image));
            assert_eq!(image.id.0 >> layout::SHIFT, matrix as usize);
            assert_eq!(image.id.0 & (usize::MAX >> 2), id);
        }
    }

    #[test]
    fn packed_texture_matches_pipe_frame_exactly() {
        for (w, h) in [(1920, 1080), (720, 1280), (1600, 802)] {
            let (tw, th) = dimensions(w, h).unwrap();
            assert_eq!(
                super::super::frame_buffer_bytes(w, h, true),
                (tw * th * 4) as usize
            );
        }
        assert_eq!(dimensions(854, 480), None);
        assert_eq!(dimensions(720, 481), None);
    }
}
