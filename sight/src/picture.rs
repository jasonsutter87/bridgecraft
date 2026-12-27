//! A photo as the model wants it: 224 by 224 pixels, whatever its shape was, and each colour from -1 to 1.
use image::{imageops, Rgb, RgbImage, RgbaImage};

pub const SIDE: usize = 224;

/// All of the red, then all of the green, then all of the blue. `None` for a photo without pixels.
pub fn prepared(photo: &RgbaImage) -> Option<Vec<f32>> {
    if photo.width() == 0 || photo.height() == 0 { return None }
    let small = imageops::resize(&on_white(photo), SIDE as u32, SIDE as u32, imageops::FilterType::Triangle);
    let mut out = vec![0.; 3 * SIDE * SIDE];
    for (i, p) in small.pixels().enumerate() {
        for (c, v) in p.0.into_iter().enumerate() { out[c * SIDE * SIDE + i] = v as f32 / 127.5 - 1. }
    }
    Some(out)
}

/// What shows through a see-through picture is white, as on a page.
fn on_white(photo: &RgbaImage) -> RgbImage {
    let mut out = RgbImage::new(photo.width(), photo.height());
    for (to, from) in out.pixels_mut().zip(photo.pixels()) {
        let [r, g, b, a] = from.0.map(u32::from);
        *to = Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a) + 127) / 255) as u8));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn colours_go_from_minus_one_to_one_and_stay_apart() {
        let v = prepared(&RgbaImage::from_pixel(50, 900, Rgba([255, 0, 51, 255]))).unwrap();
        let (one, all) = (SIDE * SIDE, v.len());
        assert_eq!(all, 3 * one);
        assert!(v[..one].iter().all(|x| *x == 1.) && v[one..2 * one].iter().all(|x| *x == -1.) && v[2 * one..].iter().all(|x| (x + 0.6).abs() < 1e-6));
    }

    #[test]
    fn rows_stay_rows() {
        // White above, black below.
        let v = prepared(&RgbaImage::from_fn(448, 448, |_, y| Rgba([if y < 224 { 255 } else { 0 }; 3].map(|c| c).into_iter().chain([255]).collect::<Vec<u8>>().try_into().unwrap()))).unwrap();
        assert_eq!((v[0], v[SIDE - 1], v[SIDE * (SIDE - 1)], v[SIDE * SIDE - 1]), (1., 1., -1., -1.));
    }

    #[test]
    fn see_through_is_white_and_odd_sizes_are_fine() {
        assert!(prepared(&RgbaImage::new(9, 9)).unwrap().iter().all(|x| *x == 1.));
        assert!(prepared(&RgbaImage::new(1, 1)).is_some() && prepared(&RgbaImage::new(5000, 1)).is_some());
        assert!(prepared(&RgbaImage::new(0, 9)).is_none() && prepared(&RgbaImage::new(0, 0)).is_none());
    }
}
