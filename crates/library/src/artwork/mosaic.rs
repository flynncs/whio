//! Pure image composition for playlist covers: no I/O, no async.

use bytes::Bytes;
use image::{DynamicImage, GenericImageView, RgbImage, imageops::FilterType};

/// Covers drawn in a mosaic: a 2×2 grid.
pub(crate) const MOSAIC_TILES: usize = 4;

/// The edge of a mosaic when the client asks for no size, matching the
/// largest size most clients request for a grid cover.
pub(crate) const DEFAULT_MOSAIC_SIZE: u32 = 600;

/// Draws a square JPEG of `size` pixels from the first four covers, each
/// centre-cropped to a square tile. `None` unless four of them decode.
pub(crate) fn compose(covers: &[Bytes], size: u32) -> Option<Bytes> {
    let tiles = covers
        .iter()
        .filter_map(|bytes| decode(bytes))
        .take(MOSAIC_TILES)
        .collect::<Vec<_>>();
    if tiles.len() < MOSAIC_TILES {
        return None;
    }

    let tile = (size / 2).max(1);
    let mut canvas = RgbImage::new(tile * 2, tile * 2);
    for (index, cover) in tiles.iter().enumerate() {
        let square = cover
            .resize_to_fill(tile, tile, FilterType::Triangle)
            .to_rgb8();
        let column = u32::try_from(index % 2).ok()?;
        let row = u32::try_from(index / 2).ok()?;
        image::imageops::replace(
            &mut canvas,
            &square,
            i64::from(column * tile),
            i64::from(row * tile),
        );
    }

    let mut encoded = std::io::Cursor::new(Vec::new());
    DynamicImage::ImageRgb8(canvas)
        .write_to(&mut encoded, image::ImageFormat::Jpeg)
        .ok()?;

    Some(Bytes::from(encoded.into_inner()))
}

fn decode(bytes: &[u8]) -> Option<DynamicImage> {
    let image = image::load_from_memory(bytes).ok()?;
    let (width, height) = image.dimensions();
    let pixels = u64::from(width) * u64::from(height);

    (pixels > 0 && pixels <= super::thumbnail::MAX_DECODED_PIXELS).then_some(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png(width: u32, height: u32, colour: [u8; 3]) -> Bytes {
        let image = RgbImage::from_pixel(width, height, image::Rgb(colour));
        let mut encoded = std::io::Cursor::new(Vec::new());
        DynamicImage::ImageRgb8(image)
            .write_to(&mut encoded, image::ImageFormat::Png)
            .unwrap();

        Bytes::from(encoded.into_inner())
    }

    fn close(actual: image::Rgb<u8>, expected: [u8; 3]) -> bool {
        actual
            .0
            .iter()
            .zip(expected)
            .all(|(actual, expected)| actual.abs_diff(expected) < 24)
    }

    #[test]
    fn four_covers_fill_the_quadrants_in_order() {
        let covers = [
            png(300, 300, [255, 0, 0]),
            png(640, 360, [0, 255, 0]),
            png(200, 400, [0, 0, 255]),
            png(500, 500, [255, 255, 0]),
        ];

        let mosaic = compose(&covers, 200).expect("four covers make a mosaic");
        let decoded = image::load_from_memory(&mosaic).unwrap().to_rgb8();

        assert_eq!(decoded.dimensions(), (200, 200));
        assert!(close(*decoded.get_pixel(50, 50), [255, 0, 0]));
        assert!(close(*decoded.get_pixel(150, 50), [0, 255, 0]));
        assert!(close(*decoded.get_pixel(50, 150), [0, 0, 255]));
        assert!(close(*decoded.get_pixel(150, 150), [255, 255, 0]));
    }

    #[test]
    fn fewer_than_four_decodable_covers_make_no_mosaic() {
        let red = png(10, 10, [255, 0, 0]);

        assert!(compose(&[red.clone(), red.clone(), red.clone()], 200).is_none());
        assert!(
            compose(
                &[
                    red.clone(),
                    red.clone(),
                    red,
                    Bytes::from_static(b"not an image")
                ],
                200
            )
            .is_none()
        );
    }

    #[test]
    fn extra_covers_past_four_are_ignored() {
        let covers = (0..6)
            .map(|shade| png(20, 20, [shade * 40, 0, 0]))
            .collect::<Vec<_>>();

        assert!(compose(&covers, 100).is_some());
    }
}
