//! Reads picture files, and writes pasted pictures as PNG.
use std::path::Path;

use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::Graphics::Gdi::{HBITMAP, HPALETTE};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, STREAM_SEEK_END, STREAM_SEEK_SET};
use windows::core::{HSTRING, Result};

/// Larger pictures are scaled down while decoding, so photos don't use up memory.
const MAX_SIDE: u32 = 2000;

pub struct Pixels {
    pub width: u32,
    pub height: u32,
    /// Premultiplied BGRA rows.
    pub data: Vec<u8>,
}

/// COM must be initialised on the calling thread.
pub fn decode(path: &Path) -> Result<Pixels> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let decoder = factory.CreateDecoderFromFilename(
            &HSTRING::from(path), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand,
        )?;
        pixels(&factory, &decoder, |width, height| (MAX_SIDE as f32 / width.max(height).max(1) as f32).min(1.0))
    }
}

/// Reads a picture of the program itself, and makes it this wide. COM must be initialised here too.
pub fn decode_bytes(bytes: &[u8], wide: u32) -> Result<Pixels> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        pixels(&factory, &decoder, |width, _| wide as f32 / width.max(1) as f32)
    }
}

/// The first picture that a file has, in the size that `scale` gives.
fn pixels(
    factory: &IWICImagingFactory, decoder: &IWICBitmapDecoder, scale: impl Fn(u32, u32) -> f32,
) -> Result<Pixels> {
    unsafe {
        let frame = decoder.GetFrame(0)?;
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let scale = scale(width, height);
        let width = ((width as f32 * scale).round() as u32).max(1);
        let height = ((height as f32 * scale).round() as u32).max(1);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&frame, width, height, WICBitmapInterpolationModeFant)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &scaler, &GUID_WICPixelFormat32bppPBGRA, WICBitmapDitherTypeNone, None, 0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut data = vec![0; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut data)?;
        Ok(Pixels { width, height, data })
    }
}

/// Encodes a bitmap as the contents of a PNG file.
pub fn png(bitmap: HBITMAP) -> Result<Vec<u8>> {
    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        // Screenshots often have a meaningless, empty transparency channel.
        let source = factory.CreateBitmapFromHBITMAP(bitmap, HPALETTE::default(), WICBitmapIgnoreAlpha)?;
        let stream = CreateStreamOnHGlobal(Default::default(), true)?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatPng, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        frame.WriteSource(&source, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()?;
        let mut len = 0;
        stream.Seek(0, STREAM_SEEK_END, Some(&mut len))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
        let mut bytes = vec![0; len as usize];
        stream.Read(bytes.as_mut_ptr().cast(), len as u32, None).ok()?;
        Ok(bytes)
    }
}
