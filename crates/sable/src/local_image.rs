use std::{fmt, io::Cursor, sync::Arc};

use gpui::{
    InteractiveElement, IntoElement, ObjectFit, RenderImage, SharedString, Styled, StyledImage, img,
};
use image::{
    AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageError, ImageFormat, ImageReader,
    Limits, RgbaImage,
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

fn inspect_webp(bytes: &[u8]) -> Result<usize, ImageFailure> {
    fn chunks(mut bytes: &[u8], frame_size: Option<(u32, u32)>) -> Result<usize, ImageFailure> {
        let mut after_alpha = false;
        let mut frames = 0usize;
        while !bytes.is_empty() {
            let header = bytes.get(..8).ok_or(ImageFailure::Invalid)?;
            let len = u32::from_le_bytes(header[4..8].try_into().unwrap()) as usize;
            let padded = len.checked_add(len & 1).ok_or(ImageFailure::Invalid)?;
            let end = 8usize.checked_add(padded).ok_or(ImageFailure::Invalid)?;
            let chunk = bytes.get(8..8 + len).ok_or(ImageFailure::Invalid)?;
            if after_alpha && &header[..4] != b"VP8 " {
                return Err(ImageFailure::Invalid);
            }
            after_alpha = false;
            match &header[..4] {
                b"VP8 " => {
                    let h = chunk.get(..10).ok_or(ImageFailure::Invalid)?;
                    if h[3..6] != [0x9d, 0x01, 0x2a] {
                        return Err(ImageFailure::Invalid);
                    }
                    let width = u16::from_le_bytes([h[6], h[7]]) & 0x3fff;
                    let height = u16::from_le_bytes([h[8], h[9]]) & 0x3fff;
                    LocalImage::check_source_size((u32::from(width), u32::from(height)))?;
                    if frame_size.is_some_and(|size| size != (u32::from(width), u32::from(height)))
                    {
                        return Err(ImageFailure::Invalid);
                    }
                }
                b"VP8L" => {
                    let h = chunk.get(..5).ok_or(ImageFailure::Invalid)?;
                    if h[0] != 0x2f {
                        return Err(ImageFailure::Invalid);
                    }
                    let bits = u32::from_le_bytes([h[1], h[2], h[3], h[4]]);
                    let width = (bits & 0x3fff) + 1;
                    let height = ((bits >> 14) & 0x3fff) + 1;
                    LocalImage::check_source_size((width, height))?;
                    if frame_size.is_some_and(|size| size != (width, height)) {
                        return Err(ImageFailure::Invalid);
                    }
                }
                b"ALPH" if frame_size.is_some() => after_alpha = true,
                b"ANMF" if frame_size.is_none() => {
                    let frame = chunk.get(..16).ok_or(ImageFailure::Invalid)?;
                    let width = u32::from(frame[6])
                        | (u32::from(frame[7]) << 8)
                        | (u32::from(frame[8]) << 16);
                    let height = u32::from(frame[9])
                        | (u32::from(frame[10]) << 8)
                        | (u32::from(frame[11]) << 16);
                    chunks(&chunk[16..], Some((width + 1, height + 1)))?;
                    frames += 1;
                    if frames > LocalImage::MAX_FRAMES {
                        return Err(ImageFailure::TooLarge);
                    }
                }
                b"ANMF" => return Err(ImageFailure::Invalid),
                _ => {}
            }
            bytes = bytes.get(end..).ok_or(ImageFailure::Invalid)?;
        }
        if after_alpha {
            return Err(ImageFailure::Invalid);
        }
        Ok(frames)
    }

    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(b"WEBP") {
        return Err(ImageFailure::Invalid);
    }
    let size = u32::from_le_bytes(
        bytes
            .get(4..8)
            .ok_or(ImageFailure::Invalid)?
            .try_into()
            .unwrap(),
    ) as usize;
    if size.checked_add(8) != Some(bytes.len()) {
        return Err(ImageFailure::Invalid);
    }
    chunks(&bytes[12..], None)
}

fn check_gif_frames(bytes: &[u8]) -> Result<usize, ImageFailure> {
    fn take<'a>(bytes: &mut &'a [u8], n: usize) -> Result<&'a [u8], ImageFailure> {
        let (head, tail) = bytes.split_at_checked(n).ok_or(ImageFailure::Invalid)?;
        *bytes = tail;
        Ok(head)
    }
    fn blocks(bytes: &mut &[u8]) -> Result<(), ImageFailure> {
        loop {
            let n = take(bytes, 1)?[0] as usize;
            if n == 0 {
                return Ok(());
            }
            take(bytes, n)?;
        }
    }
    fn palette_size(flags: u8) -> usize {
        if flags & 0x80 == 0 {
            0
        } else {
            3 << ((flags & 7) + 1)
        }
    }

    let mut input = bytes;
    let header = take(&mut input, 13)?;
    if &header[..6] != b"GIF87a" && &header[..6] != b"GIF89a" {
        return Err(ImageFailure::Invalid);
    }
    let width = u16::from_le_bytes([header[6], header[7]]) as u32;
    let height = u16::from_le_bytes([header[8], header[9]]) as u32;
    LocalImage::check_source_size((width, height))?;
    take(&mut input, palette_size(header[10]))?;
    let mut count = 0u64;
    loop {
        match take(&mut input, 1)?[0] {
            0x3b => return Ok(count as usize),
            0x21 => {
                take(&mut input, 1)?;
                blocks(&mut input)?;
            }
            0x2c => {
                let descriptor = take(&mut input, 9)?;
                let left = u16::from_le_bytes([descriptor[0], descriptor[1]]) as u32;
                let top = u16::from_le_bytes([descriptor[2], descriptor[3]]) as u32;
                let frame_width = u16::from_le_bytes([descriptor[4], descriptor[5]]) as u32;
                let frame_height = u16::from_le_bytes([descriptor[6], descriptor[7]]) as u32;
                if frame_width == 0
                    || frame_height == 0
                    || left + frame_width > width
                    || top + frame_height > height
                {
                    return Err(ImageFailure::Invalid);
                }
                count += 1;
                if count > LocalImage::MAX_FRAMES as u64
                    || count * u64::from(width) * u64::from(height) > LocalImage::MAX_FRAME_WORK
                {
                    return Err(ImageFailure::TooLarge);
                }
                take(&mut input, palette_size(descriptor[8]))?;
                take(&mut input, 1)?;
                blocks(&mut input)?;
            }
            _ => return Err(ImageFailure::Invalid),
        }
    }
}

impl From<ImageError> for ImageFailure {
    fn from(error: ImageError) -> Self {
        match error {
            ImageError::Limits(_) => Self::TooLarge,
            ImageError::Unsupported(_) => Self::Unsupported,
            _ => Self::Invalid,
        }
    }
}

/// An image shared by previews and dialogs. Construction and display use
/// only the supplied bytes. Neither opens files nor resolves URLs.
#[derive(Clone)]
pub struct LocalImage(Arc<RenderImage>);

impl LocalImage {
    pub const MAX_BYTES: usize = 16 * 1024 * 1024;
    pub const MAX_SIDE: u32 = 4096;
    pub const MAX_PIXELS: u32 = 8 * 1024 * 1024;
    const MAX_SOURCE_SIDE: u32 = 8192;
    const MAX_SOURCE_PIXELS: u64 = 32 * 1024 * 1024;
    const MAX_FRAME_WORK: u64 = 64 * 1024 * 1024;
    const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;
    const MAX_FRAMES: usize = 128;

    fn check_size(width: u32, height: u32) -> Result<(), ImageFailure> {
        if width == 0 || height == 0 {
            return Err(ImageFailure::Invalid);
        }
        if width > Self::MAX_SIDE
            || height > Self::MAX_SIDE
            || u64::from(width) * u64::from(height) > u64::from(Self::MAX_PIXELS)
        {
            return Err(ImageFailure::TooLarge);
        }
        Ok(())
    }

    /// Decode a PNG, JPEG, GIF or WebP on a worker before mounting the preview.
    /// Source images are limited to 8192 pixels per side and 32 megapixels.
    /// Animations are limited to 128 frames, 64 megapixels of decoding work and
    /// 64 MiB of retained pixels. Frames are reduced to fit the retained limit.
    /// Playback repeats and follows GPUI's reduced-motion setting.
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
        let frame_count = match format {
            ImageFormat::WebP => inspect_webp(bytes)?,
            ImageFormat::Gif => check_gif_frames(bytes)?,
            _ => 0,
        };
        let mut limits = Limits::default();
        limits.max_image_width = Some(Self::MAX_SOURCE_SIDE);
        limits.max_image_height = Some(Self::MAX_SOURCE_SIDE);
        limits.max_alloc = Some(256 * 1024 * 1024);
        if format == ImageFormat::Gif {
            let mut decoder = image::codecs::gif::GifDecoder::new(Cursor::new(bytes))?;
            decoder.set_limits(limits)?;
            let dimensions = decoder.dimensions();
            Self::check_source_size(dimensions)?;
            return Self::from_frames(
                decoder.into_frames(),
                dimensions,
                image::metadata::Orientation::NoTransforms,
                frame_count,
            );
        }
        if format == ImageFormat::WebP {
            let mut decoder = image::codecs::webp::WebPDecoder::new(Cursor::new(bytes))?;
            decoder.set_limits(limits)?;
            let dimensions = decoder.dimensions();
            Self::check_source_size(dimensions)?;
            let orientation = decoder.orientation()?;
            if decoder.has_animation() {
                return Self::from_frames(
                    decoder.into_frames(),
                    dimensions,
                    orientation,
                    frame_count,
                );
            }
            let mut image = DynamicImage::from_decoder(decoder)?;
            image.apply_orientation(orientation);
            return Ok(Self::from_pixels(
                Self::resize(image, Self::MAX_PIXELS).into_rgba8(),
            ));
        }
        let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let (width, height) = decoder.dimensions();
        Self::check_source_size((width, height))?;
        let orientation = decoder.orientation()?;
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        Ok(Self::from_pixels(
            Self::resize(image, Self::MAX_PIXELS).into_rgba8(),
        ))
    }

    fn check_source_size((width, height): (u32, u32)) -> Result<(), ImageFailure> {
        if width == 0 || height == 0 {
            return Err(ImageFailure::Invalid);
        }
        if width > Self::MAX_SOURCE_SIDE
            || height > Self::MAX_SOURCE_SIDE
            || u64::from(width) * u64::from(height) > Self::MAX_SOURCE_PIXELS
        {
            return Err(ImageFailure::TooLarge);
        }
        Ok(())
    }

    fn resize(image: DynamicImage, max_pixels: u32) -> DynamicImage {
        let width = image.width();
        let height = image.height();
        let factor = (Self::MAX_SIDE as f64 / f64::from(width.max(height)))
            .min((f64::from(max_pixels) / (f64::from(width) * f64::from(height))).sqrt())
            .min(1.0);
        if factor == 1.0 {
            image
        } else {
            image.resize(
                (f64::from(width) * factor).floor().max(1.0) as u32,
                (f64::from(height) * factor).floor().max(1.0) as u32,
                image::imageops::FilterType::Triangle,
            )
        }
    }

    fn from_frames(
        frames: image::Frames<'_>,
        dimensions: (u32, u32),
        orientation: image::metadata::Orientation,
        frame_count: usize,
    ) -> Result<Self, ImageFailure> {
        let source_pixels = u64::from(dimensions.0) * u64::from(dimensions.1);
        if frame_count == 0 {
            return Err(ImageFailure::Invalid);
        }
        if frame_count > Self::MAX_FRAMES
            || source_pixels * frame_count as u64 > Self::MAX_FRAME_WORK
        {
            return Err(ImageFailure::TooLarge);
        }
        let pixels_per_frame =
            (Self::MAX_FRAME_BYTES / 4 / frame_count).min(Self::MAX_PIXELS as usize) as u32;
        let mut output = Vec::new();
        let mut retained = 0usize;
        for frame in frames {
            if output.len() >= Self::MAX_FRAMES
                || source_pixels * (output.len() as u64 + 1) > Self::MAX_FRAME_WORK
            {
                return Err(ImageFailure::TooLarge);
            }
            let frame = frame?;
            let delay = frame.delay();
            let mut image = DynamicImage::ImageRgba8(frame.into_buffer());
            image.apply_orientation(orientation);
            let mut pixels = Self::resize(image, pixels_per_frame).into_rgba8();
            retained += pixels.len();
            if retained > Self::MAX_FRAME_BYTES {
                return Err(ImageFailure::TooLarge);
            }
            for pixel in pixels.pixels_mut() {
                pixel.0.swap(0, 2);
            }
            output.push(Frame::from_parts(pixels, 0, 0, delay));
        }
        if output.len() != frame_count {
            return Err(ImageFailure::Invalid);
        }
        Ok(Self(Arc::new(RenderImage::new(output))))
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
        (0..self.0.frame_count())
            .filter_map(|i| self.0.as_bytes(i))
            .map(<[u8]>::len)
            .sum()
    }

    /// Fit without cropping in an existing target such as a list row. Reserve
    /// the same height (1 to 520 logical pixels) while loading. Mount this image
    /// once per identified container, or use [Self::fitted_with_id].
    pub fn fitted(&self, height: f32) -> SableElement {
        self.fit(
            format!("sable-image-instance-{}", self.0.id.0),
            height.min(520.),
        )
    }

    /// Fit an image with a stable ID distinct from other images in the same container.
    pub fn fitted_with_id(&self, id: impl Into<String>, height: f32) -> SableElement {
        self.fit(format!("sable-image-id-{}", id.into()), height.min(520.))
    }

    fn fit(&self, id: String, height: f32) -> SableElement {
        SableElement::from_any(
            img(self.0.clone())
                .id(SharedString::from(id))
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
            image.fit(
                "sable-enlarged-image".into(),
                ui.viewport_height() * 0.85 - 96.,
            )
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
        let id = id.into();
        let caption = self.action_button(id.clone(), label.into(), None, enlarge);
        SableElement::spaced_stack(4., vec![caption, image.fitted_with_id(id, height)])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chunk(tag: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut result = tag.to_vec();
        result.extend((data.len() as u32).to_le_bytes());
        result.extend(data);
        if !data.len().is_multiple_of(2) {
            result.push(0);
        }
        result
    }

    fn webp_riff(chunks: &[u8]) -> Vec<u8> {
        let mut out = b"RIFF".to_vec();
        out.extend(((chunks.len() + 4) as u32).to_le_bytes());
        out.extend(b"WEBP");
        out.extend(chunks);
        out
    }

    fn animated_webp() -> Vec<u8> {
        let mut chunks = chunk(b"VP8X", &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        chunks.extend(chunk(b"ANIM", &[0; 6]));
        for (color, delay) in [([255, 0, 0, 255], 70), ([0, 0, 255, 255], 130)] {
            let mut still = Cursor::new(Vec::new());
            DynamicImage::ImageRgba8(RgbaImage::from_pixel(1, 1, image::Rgba(color)))
                .write_to(&mut still, ImageFormat::WebP)
                .unwrap();
            let mut frame = vec![0; 16];
            frame[12] = delay;
            frame.extend_from_slice(&still.get_ref()[12..]);
            chunks.extend(chunk(b"ANMF", &frame));
        }
        webp_riff(&chunks)
    }

    fn animated_gif(count: usize) -> Vec<u8> {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            for i in 0..count {
                let color = if i % 2 == 0 {
                    [255, 0, 0, 255]
                } else {
                    [0, 0, 255, 255]
                };
                let delay = if i % 2 == 0 { 70 } else { 130 };
                encoder
                    .encode_frame(Frame::from_parts(
                        RgbaImage::from_pixel(1, 1, image::Rgba(color)),
                        0,
                        0,
                        image::Delay::from_numer_denom_ms(delay, 1),
                    ))
                    .unwrap();
            }
        }
        bytes
    }

    #[cfg(feature = "platform")]
    #[test]
    fn gpui_paints_advancing_frames_and_respects_reduced_motion() {
        use gpui::{
            AppContext, Context, DevicePixels, Entity, HeadlessAppContext, HeadlessAtlas,
            ParentElement, PlatformAtlas, PlatformHeadlessRenderer, Render, Scene, Size, Window,
            div, size,
        };
        use std::sync::Mutex;

        struct Recording {
            atlas: Arc<HeadlessAtlas>,
            tiles: Arc<Mutex<Vec<Vec<gpui::TileId>>>>,
        }
        impl PlatformHeadlessRenderer for Recording {
            fn sprite_atlas(&self) -> Arc<dyn PlatformAtlas> {
                self.atlas.clone()
            }
            fn render_scene(&mut self, scene: &Scene, _: Size<DevicePixels>) -> anyhow::Result<()> {
                self.tiles.lock().unwrap().push(
                    scene
                        .polychrome_sprites
                        .iter()
                        .map(|sprite| sprite.tile.tile_id)
                        .collect(),
                );
                Ok(())
            }
            fn render_scene_to_image(
                &mut self,
                scene: &Scene,
                size: Size<DevicePixels>,
            ) -> anyhow::Result<RgbaImage> {
                self.render_scene(scene, size)?;
                Ok(RgbaImage::new(1, 1))
            }
        }
        struct View(LocalImage, LocalImage);
        impl Render for View {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div()
                    .flex()
                    .flex_col()
                    .child(self.0.fitted(32.).0)
                    .child(self.0.fit("sable-enlarged-image".into(), 32.).0)
                    .child(self.1.fitted(32.).0)
                    .child(self.1.fit("another-enlarged-image".into(), 32.).0)
            }
        }
        let tiles = Arc::new(Mutex::new(Vec::new()));
        let saved_tiles = tiles.clone();
        let platform = gpui_platform::current_platform(true);
        let mut cx =
            HeadlessAppContext::with_platform(platform.text_system(), Arc::new(()), move || {
                Ok(Some(Box::new(Recording {
                    atlas: Arc::new(HeadlessAtlas::default()),
                    tiles: saved_tiles.clone(),
                })))
            });
        let image = LocalImage::decode(&animated_gif(2)).unwrap();
        let webp = LocalImage::decode(&animated_webp()).unwrap();
        let window = cx
            .open_window(size(px(100.), px(200.)), |_, cx| -> Entity<View> {
                cx.new(|_| View(image, webp))
            })
            .unwrap();
        let draw = |cx: &mut HeadlessAppContext| {
            cx.update_window(window.into(), |_, window, cx| {
                window.refresh();
                window.draw(cx).clear(cx);
                window.render_to_image().unwrap();
            })
            .unwrap();
            tiles.lock().unwrap().last().unwrap().clone()
        };
        cx.update_window(window.into(), |_, window, _| window.activate_window())
            .unwrap();
        cx.run_until_parked();
        assert!(
            cx.update_window(window.into(), |_, window, _| window.is_window_active())
                .unwrap()
        );
        let first = draw(&mut cx);
        assert_eq!(first.len(), 4);
        std::thread::sleep(std::time::Duration::from_millis(90));
        let second = draw(&mut cx);
        assert_eq!(second.len(), 4);
        assert!(first.iter().zip(&second).all(|(a, b)| a != b));
        cx.update(|app| app.set_reduce_motion(true));
        std::thread::sleep(std::time::Duration::from_millis(160));
        let stopped = draw(&mut cx);
        std::thread::sleep(std::time::Duration::from_millis(160));
        assert_eq!(stopped, draw(&mut cx));
    }

    #[test]
    fn preserves_animation_frames_colors_and_delays() {
        for bytes in [animated_gif(2), animated_webp()] {
            let image = LocalImage::decode(&bytes).unwrap();
            assert_eq!(image.0.frame_count(), 2);
            assert_eq!(image.byte_len(), 8);
            assert_eq!(image.0.as_bytes(0).unwrap(), &[0, 0, 255, 255]);
            assert_eq!(image.0.as_bytes(1).unwrap(), &[255, 0, 0, 255]);
            assert_eq!(image.0.delay(0).numer_denom_ms(), (70, 1));
            assert_eq!(image.0.delay(1).numer_denom_ms(), (130, 1));
        }
    }

    #[test]
    fn scales_animation_to_retained_budget() {
        let mut bytes = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
            for _ in 0..40 {
                encoder
                    .encode_frame(Frame::new(RgbaImage::from_pixel(
                        1024,
                        768,
                        image::Rgba([10, 20, 30, 255]),
                    )))
                    .unwrap();
            }
        }
        let image = LocalImage::decode(&bytes).unwrap();
        assert_eq!(image.0.frame_count(), 40);
        assert!(image.byte_len() <= LocalImage::MAX_FRAME_BYTES);
        assert!(image.byte_len() < 40 * 1024 * 768 * 4);
        assert_eq!(&image.0.as_bytes(0).unwrap()[..4], &[30, 20, 10, 255]);
    }

    #[test]
    fn applies_jpeg_exif_orientation() {
        let mut source = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(3, 2)
            .write_to(&mut source, ImageFormat::Jpeg)
            .unwrap();
        let exif = [
            b'E', b'x', b'i', b'f', 0, 0, b'I', b'I', 42, 0, 8, 0, 0, 0, 1, 0, 0x12, 1, 3, 0, 1, 0,
            0, 0, 6, 0, 0, 0, 0, 0, 0, 0,
        ];
        let mut jpeg = source.into_inner();
        let mut segment = vec![0xff, 0xe1];
        segment.extend(((exif.len() + 2) as u16).to_be_bytes());
        segment.extend(exif);
        jpeg.splice(2..2, segment);
        let image = LocalImage::decode(&jpeg).unwrap();
        assert_eq!(image.0.size(0).width.0, 2);
        assert_eq!(image.0.size(0).height.0, 3);
    }

    #[test]
    fn rejects_too_many_frames_and_oversized_embedded_vp8() {
        assert!(matches!(
            LocalImage::decode(&animated_gif(129)),
            Err(ImageFailure::TooLarge)
        ));
        let mut costly = animated_gif(3);
        costly[6..8].copy_from_slice(&8192u16.to_le_bytes());
        costly[8..10].copy_from_slice(&4096u16.to_le_bytes());
        assert!(matches!(
            LocalImage::decode(&costly),
            Err(ImageFailure::TooLarge)
        ));
        let mut webp = animated_webp();
        let vp8 = chunk(b"VP8 ", &[0, 0, 0, 0x9d, 1, 0x2a, 0xff, 0x3f, 0xff, 0x3f]);
        let mut frame = vec![0; 16];
        frame.extend(vp8);
        let mut chunks = chunk(b"VP8X", &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        chunks.extend(chunk(b"ANIM", &[0; 6]));
        chunks.extend(chunk(b"ANMF", &frame));
        webp.truncate(4);
        webp.extend(((chunks.len() + 4) as u32).to_le_bytes());
        webp.extend(b"WEBP");
        webp.extend(chunks);
        assert!(matches!(
            LocalImage::decode(&webp),
            Err(ImageFailure::TooLarge)
        ));
        let vp8 = chunk(b"VP8 ", &[0, 0, 0, 0x9d, 1, 0x2a, 0xff, 0x3f, 0xff, 0x3f]);
        assert!(matches!(
            LocalImage::decode(&webp_riff(&vp8)),
            Err(ImageFailure::TooLarge)
        ));
        let vp8l = chunk(b"VP8L", &[0x2f, 0xff, 0xff, 0xff, 0x0f]);
        assert!(matches!(
            LocalImage::decode(&webp_riff(&vp8l)),
            Err(ImageFailure::TooLarge)
        ));
        let mut frame = vec![0; 16];
        frame.extend(chunk(b"ALPH", &[0]));
        frame.extend(chunk(
            b"JUNK",
            &[0, 0, 0, 0x9d, 1, 0x2a, 0xff, 0x3f, 0xff, 0x3f],
        ));
        let mut chunks = chunk(b"VP8X", &[2, 0, 0, 0, 0, 0, 0, 0, 0, 0]);
        chunks.extend(chunk(b"ANIM", &[0; 6]));
        chunks.extend(chunk(b"ANMF", &frame));
        assert!(matches!(
            LocalImage::decode(&webp_riff(&chunks)),
            Err(ImageFailure::Invalid)
        ));
    }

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
        DynamicImage::new_rgb8(8193, 1)
            .write_to(&mut png, ImageFormat::Png)
            .unwrap();
        assert!(matches!(
            LocalImage::decode(png.get_ref()),
            Err(ImageFailure::TooLarge)
        ));
        let mut large = Cursor::new(Vec::new());
        DynamicImage::new_rgb8(4097, 2049)
            .write_to(&mut large, ImageFormat::Png)
            .unwrap();
        let decoded = LocalImage::decode(large.get_ref()).unwrap();
        assert!(decoded.byte_len() <= LocalImage::MAX_PIXELS as usize * 4);
        assert!(decoded.byte_len() < 4097 * 2049 * 4);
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
