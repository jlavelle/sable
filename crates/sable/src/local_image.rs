use std::{fmt, io::Cursor, sync::Arc};

use gpui::{IntoElement, ObjectFit, RenderImage, Styled, StyledImage, img};
use image::{
    DynamicImage, Frame, ImageDecoder, ImageError, ImageFormat, ImageReader, Limits, RgbaImage,
};

use super::{CustomModalSpec, SableElement, UiFrame, px};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ImageFailure {
    TooLarge,
    Unsupported,
    Invalid,
}

impl fmt::Display for ImageFailure {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::TooLarge => "Image exceeds preview limits",
            Self::Unsupported => "Expected a PNG, JPEG, GIF or WebP image",
            Self::Invalid => "Invalid image data",
        })
    }
}

impl std::error::Error for ImageFailure {}

impl From<ImageError> for ImageFailure {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::Limits(_) => Self::TooLarge,
            ImageError::Unsupported(_) => Self::Unsupported,
            _ => Self::Invalid,
        }
    }
}

/// A still image shared by previews and dialogs. Construction and display use
/// only the supplied bytes. Neither opens files nor resolves URLs.
#[derive(Clone)]
pub struct LocalImage(Arc<RenderImage>);

impl LocalImage {
    pub const MAX_BYTES: usize = 16 * 1024 * 1024;
    pub const MAX_SIDE: u32 = 4096;
    pub const MAX_PIXELS: u32 = 8 * 1024 * 1024;

    fn check_size(width: u32, height: u32) -> Result<(), ImageFailure> {
        if width == 0 || height == 0 {
            return Err(ImageFailure::Invalid);
        }
        if width > Self::MAX_SIDE || height > Self::MAX_SIDE || width * height > Self::MAX_PIXELS {
            return Err(ImageFailure::TooLarge);
        }
        Ok(())
    }

    /// Decode the first frame of a PNG, JPEG, GIF or WebP. Call on a worker
    /// before mounting the preview. Keep the result while it is on screen.
    pub fn decode(bytes: &[u8]) -> Result<Self, ImageFailure> {
        if bytes.len() > Self::MAX_BYTES {
            return Err(ImageFailure::TooLarge);
        }
        let format = image::guess_format(bytes)?;
        if !matches!(
            format,
            ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP
        ) {
            return Err(ImageFailure::Unsupported);
        }
        let mut limits = Limits::default();
        limits.max_image_width = Some(Self::MAX_SIDE);
        limits.max_image_height = Some(Self::MAX_SIDE);
        limits.max_alloc = Some(64 * 1024 * 1024);
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let (width, height) = decoder.dimensions();
        Self::check_size(width, height)?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Ok(Self::from_pixels(image.into_rgba8()))
    }

    /// Build from tightly packed, unpremultiplied RGBA pixels on a worker.
    pub fn from_rgba(width: u32, height: u32, bytes: Vec<u8>) -> Result<Self, ImageFailure> {
        Self::check_size(width, height)?;
        if bytes.len() != (width * height * 4) as usize {
            return Err(ImageFailure::Invalid);
        }
        let pixels = RgbaImage::from_raw(width, height, bytes).ok_or(ImageFailure::Invalid)?;
        Ok(Self::from_pixels(pixels))
    }

    fn from_pixels(mut pixels: RgbaImage) -> Self {
        for pixel in pixels.pixels_mut() {
            pixel.0.swap(0, 2);
        }
        Self(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
    }

    /// Count decoded pixel bytes for cache eviction.
    pub fn byte_len(&self) -> usize {
        self.0.as_bytes(0).map_or(0, <[u8]>::len)
    }

    /// Fit without cropping in an existing target such as a list row. Reserve
    /// the same height (1 to 520 logical pixels) while loading.
    pub fn fitted(&self, height: f32) -> SableElement {
        self.fit(height.min(520.))
    }

    fn fit(&self, height: f32) -> SableElement {
        SableElement::from_any(
            img(self.0.clone())
                .w_full()
                .h(px(height.max(1.)))
                .flex_shrink_0()
                .object_fit(ObjectFit::Contain)
                .into_any_element(),
        )
    }

    /// Push as a custom modal. Escape or Close returns to the preview target.
    pub fn enlarged<Msg: Clone + 'static>(
        &self,
        title: impl Into<String>,
        on_dismiss: Msg,
    ) -> CustomModalSpec<Msg> {
        let image = self.clone();
        CustomModalSpec::new(title, on_dismiss, move |ui| {
            image.fit(ui.viewport_height() * 0.85 - 96.)
        })
        .width_px(960.)
        .fits_content()
    }
}

impl<Msg: Clone + 'static> UiFrame<'_, Msg> {
    /// Mount a fitted image with a focusable caption. Handle the caption's
    /// message by opening [LocalImage::enlarged]. For an already focusable
    /// list row use [LocalImage::fitted] and handle row activation instead.
    pub fn image_preview(
        &mut self,
        id: impl Into<String>,
        label: impl Into<String>,
        image: &LocalImage,
        height: f32,
        enlarge: Msg,
    ) -> SableElement {
        let caption = self.action_button(id, label.into(), None, enlarge);
        SableElement::spaced_stack(4., vec![caption, image.fitted(height)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_only_local_rasters() {
        for source in [
            "https://example.org/image.png",
            "file:///example.gif",
            "/tmp/image.png",
            "<svg/>",
        ] {
            assert!(LocalImage::decode(source.as_bytes()).is_err());
        }
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Gif,
            ImageFormat::WebP,
        ] {
            let mut data = Cursor::new(Vec::new());
            DynamicImage::ImageRgb8(image::RgbImage::from_pixel(3, 2, image::Rgb([247, 39, 12])))
                .write_to(&mut data, format)
                .unwrap();
            let decoded = LocalImage::decode(data.get_ref()).unwrap();
            assert_eq!(decoded.byte_len(), 24);
            let pixel = &decoded.0.as_bytes(0).unwrap()[..4];
            assert!(
                pixel[0] < 24 && pixel[2] > 230 && pixel[3] == 255,
                "{format:?} {pixel:?}"
            );
        }
    }

    #[test]
    fn limits_apply_before_allocating_pixels() {
        assert!(matches!(
            LocalImage::decode(&vec![0; LocalImage::MAX_BYTES + 1]),
            Err(ImageFailure::TooLarge)
        ));
        let mut png = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(4097, 1)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        assert!(matches!(
            LocalImage::decode(png.get_ref()),
            Err(ImageFailure::TooLarge)
        ));
        assert!(LocalImage::check_size(4096, 2048).is_ok());
        for (width, height) in [(4097, 1), (4096, 2049), (u32::MAX, u32::MAX)] {
            assert!(matches!(
                LocalImage::from_rgba(width, height, vec![]),
                Err(ImageFailure::TooLarge)
            ));
        }
        for len in [0, 3, 5] {
            assert!(LocalImage::from_rgba(1, 1, vec![0; len]).is_err());
        }
        assert!(LocalImage::from_rgba(0, 1, vec![]).is_err());
    }
}
