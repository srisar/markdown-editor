//! Sending pages to a printer. They are drawn and not copied as pictures, so a printer that writes PDF files
//! gets real text.
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_WARP;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::DirectWrite::{DWRITE_FACTORY_TYPE_SHARED, DWriteCreateFactory, IDWriteFactory};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::Graphics::Printing::PrintTicket::*;
use windows::Win32::Storage::Xps::Printing::*;
use windows::Win32::System::Com::StructuredStorage::CreateStreamOnHGlobal;
use windows::Win32::System::Com::*;
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::UI::Controls::Dialogs::*;
use windows::core::{Error, HSTRING, Interface, Result, w};

use mdcore::model::{Block, Document, Kind};

use crate::viewer::{Paper, Print, draw_pages};

/// A printer with the choices that the user made for it.
pub struct Printer {
    name: HSTRING,
    /// A `DEVMODEW` with what follows it.
    mode: Vec<u8>,
}

/// How many lines of plain text go into one block. Laying out one block is one step.
const LINES: usize = 50;

/// Shows the print dialog of Windows. `None` means it was cancelled.
pub fn choose(owner: HWND) -> Result<Option<Printer>> {
    let mut request = PRINTDLGEXW {
        lStructSize: size_of::<PRINTDLGEXW>() as u32,
        hwndOwner: owner,
        Flags: PD_NOSELECTION | PD_NOCURRENTPAGE | PD_NOPAGENUMS | PD_USEDEVMODECOPIESANDCOLLATE,
        nCopies: 1,
        nStartPage: START_PAGE_GENERAL,
        ..Default::default()
    };
    unsafe {
        PrintDlgExW(&mut request)?;
        let read = |memory: HGLOBAL| {
            let start = GlobalLock(memory) as *const u8;
            let bytes = if start.is_null() {
                Vec::new()
            } else {
                std::slice::from_raw_parts(start, GlobalSize(memory)).to_vec()
            };
            let _ = GlobalUnlock(memory);
            let _ = GlobalFree(Some(memory));
            bytes
        };
        let (names, mode) = (read(request.hDevNames), read(request.hDevMode));
        if request.dwResultAction != PD_RESULT_PRINT {
            return Ok(None);
        }
        // `DEVNAMES` starts with where its names are, in letters: the driver, the printer and the port.
        let unit = |index: usize| names.get(2 * index..2 * index + 2).map_or(0, |pair| u16::from_le_bytes([pair[0], pair[1]]));
        let name: Vec<u16> = (unit(1) as usize..).map(unit).take_while(|unit| *unit != 0).collect();
        Ok(Some(Printer { name: HSTRING::from_wide(&name), mode }))
    }
}

impl Printer {
    fn paper(&self) -> Result<Paper> {
        unsafe {
            let mode = (!self.mode.is_empty()).then_some(self.mode.as_ptr().cast());
            let dc = CreateICW(w!("WINSPOOL"), &self.name, None, mode);
            if dc.is_invalid() {
                return Err(Error::from_thread());
            }
            let size = |pixels, dots| GetDeviceCaps(Some(dc), pixels) as f32 * 96.0 / GetDeviceCaps(Some(dc), dots).max(1) as f32;
            let paper = Paper { width: size(PHYSICALWIDTH, LOGPIXELSX), height: size(PHYSICALHEIGHT, LOGPIXELSY) };
            let _ = DeleteDC(dc);
            Ok(paper)
        }
    }

    /// The choices of the user in the form that newer parts of Windows read.
    fn ticket(&self) -> Result<Option<IStream>> {
        if self.mode.is_empty() {
            return Ok(None);
        }
        unsafe {
            let stream = CreateStreamOnHGlobal(Default::default(), true)?;
            let provider = PTOpenProvider(&self.name, 1)?;
            let mode = self.mode.as_ptr().cast();
            let written = PTConvertDevModeToPrintTicket(provider, self.mode.len() as u32, mode, kPTJobScope, &stream);
            let _ = PTCloseProvider(provider);
            written?;
            stream.Seek(0, STREAM_SEEK_SET, None)?;
            Ok(Some(stream))
        }
    }
}

/// Prints, and returns the number of pages. `None` means it was cancelled, as when a printer that writes files
/// asks for a name.
pub fn print(printer: &Printer, print: Print) -> Result<Option<usize>> {
    match send(printer, print) {
        Ok(count) => Ok(Some(count)),
        Err(error) if is_cancel(&error) => Ok(None),
        Err(error) => Err(error),
    }
}

fn is_cancel(error: &Error) -> bool {
    [ERROR_CANCELLED.to_hresult(), ERROR_PRINT_CANCELLED.to_hresult(), E_ABORT].contains(&error.code())
}

fn send(printer: &Printer, print: Print) -> Result<usize> {
    unsafe {
        let paper = printer.paper()?;
        let factory: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        // Windows' own drawing on the processor: nothing is shown, so the graphics card would be no help.
        let mut device = None;
        D3D11CreateDevice(
            None, D3D_DRIVER_TYPE_WARP, HMODULE::default(), D3D11_CREATE_DEVICE_BGRA_SUPPORT, None, D3D11_SDK_VERSION,
            Some(&mut device), None, None,
        )?;
        let device: IDXGIDevice = device.ok_or_else(Error::empty)?.cast()?;
        let device = factory.CreateDevice(&device)?;
        let context = device.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;

        let pictures: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let targets: IPrintDocumentPackageTargetFactory =
            CoCreateInstance(&PrintDocumentPackageTargetFactory, None, CLSCTX_INPROC_SERVER)?;
        let title = HSTRING::from(&print.title);
        let ticket = printer.ticket()?;
        let target =
            targets.CreateDocumentPackageTargetForPrintJob(&printer.name, &title, None, ticket.as_ref())?;
        let control = device.CreatePrintControl(&pictures, &target, None)?;
        let size = windows::Win32::Graphics::Direct2D::Common::D2D_SIZE_F { width: paper.width, height: paper.height };
        let count = draw_pages(&context, dwrite, print, paper, |page| control.AddPage(page, size, None, None, None));
        if count.is_err() {
            // Otherwise the pages before the error would still be printed.
            let _ = target.Cancel();
        }
        // Without this, the job would stay open, also after an error.
        let closed = control.Close();
        let count = count?;
        closed?;
        Ok(count)
    }
}

/// Plain text as a document: blocks of code without any language.
pub fn plain_document(text: &str) -> Document {
    // Lines end where they do in the editor. The layout would also end them at some other characters.
    let text = text.replace("\r\n", "\n").replace(['\u{b}', '\u{c}', '\u{85}', '\u{2028}', '\u{2029}'], " ");
    let mut lines: Vec<&str> = text.split(['\n', '\r']).collect();
    lines.pop_if(|last| last.is_empty());
    let digits = lines.len().max(1).ilog10() as usize + 1;
    let block = |(index, lines): (usize, &[&str])| Block {
        kind: Kind::Code {
            lang: String::new(),
            text: lines.join("\n"),
            first: false,
            last: false,
            line: index * LINES + 1,
            digits,
            lines: None,
        },
        src: 0..0,
        containers: Vec::new(),
        tight: false,
    };
    Document { blocks: lines.chunks(LINES).enumerate().map(block).collect(), words: 0 }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use mdcore::model::{Syntax, parse_with};
    use mdcore::settings::Settings;
    use windows::Win32::System::Ole::OleInitialize;

    use super::*;
    use crate::script_fonts::ScriptFonts;
    use crate::viewer::{CodeLook, Fonts};

    #[test]
    fn plain_text_keeps_its_lines_and_their_numbers() {
        let text: String = (1..=120).map(|line| format!("line {line}\n")).collect();
        let blocks = plain_document(&text).blocks;
        let first = |block: &Block| match &block.kind {
            Kind::Code { text, line, digits, .. } => (text.lines().next().unwrap().to_string(), *line, *digits),
            _ => unreachable!(),
        };
        let starts: Vec<_> = blocks.iter().map(first).collect();
        assert_eq!(starts, [("line 1".into(), 1, 3), ("line 51".into(), 51, 3), ("line 101".into(), 101, 3)]);
        assert!(plain_document("").blocks.is_empty());
    }

    #[test]
    fn plain_text_has_the_lines_of_the_editor() {
        let of = |text: &str| match plain_document(text).blocks.remove(0).kind {
            Kind::Code { text, digits, .. } => (text, digits),
            _ => unreachable!(),
        };
        // Line ends of old Macs, and mixed ones.
        assert_eq!(of("a\rb\r\nc\n\nd\r"), ("a\nb\nc\n\nd".into(), 1));
        assert_eq!(of(&"x\r".repeat(12)).1, 2);
        // The layout would begin a new line at these, but the editor doesn't.
        assert_eq!(of("a\u{c}b\u{b}c\u{85}d\u{2028}e\u{2029}f"), ("a b c d e f".into(), 1));
    }

    /// The usual choices for a printer, but on A4 in landscape.
    fn landscape(name: &HSTRING) -> Vec<u8> {
        use windows::Win32::Graphics::Printing::{ClosePrinter, DocumentPropertiesW, OpenPrinterW};
        unsafe {
            let mut printer = Default::default();
            OpenPrinterW(name, &mut printer, None).unwrap();
            let size = DocumentPropertiesW(None, printer, name, None, None, 0);
            let mut bytes = vec![0u8; size as usize];
            let mode = bytes.as_mut_ptr().cast::<DEVMODEW>();
            DocumentPropertiesW(None, printer, name, Some(mode), None, DM_OUT_BUFFER.0);
            (*mode).Anonymous1.Anonymous1.dmOrientation = DMORIENT_LANDSCAPE as i16;
            (*mode).Anonymous1.Anonymous1.dmPaperSize = DMPAPER_A4 as i16;
            (*mode).dmFields |= DM_ORIENTATION | DM_PAPERSIZE;
            let _ = ClosePrinter(printer);
            bytes
        }
    }

    #[test]
    #[ignore]
    fn the_choices_of_the_user_decide_the_paper() {
        let name = HSTRING::from("Microsoft Print to PDF");
        let printer = Printer { mode: landscape(&name), name };
        let paper = printer.paper().unwrap();
        assert_eq!([paper.width, paper.height].map(f32::round), [1123.0, 794.0]);
        unsafe { OleInitialize(None).unwrap() };
        let stream = printer.ticket().unwrap().unwrap();
        let (mut bytes, mut len) = (vec![0u8; 1 << 16], 0);
        unsafe { stream.Read(bytes.as_mut_ptr().cast(), bytes.len() as u32, Some(&mut len)).ok().unwrap() };
        let ticket = String::from_utf8_lossy(&bytes[..len as usize]).into_owned();
        assert!(ticket.contains("Landscape") && ticket.contains("ISOA4"), "{ticket}");
    }

    fn pdf_printer() -> Printer {
        let name = HSTRING::from("Microsoft Print to PDF");
        Printer { mode: landscape(&name), name }
    }

    /// Needs somebody who cancels the window that asks for a file.
    #[test]
    #[ignore]
    fn cancelling_is_no_error() {
        unsafe { OleInitialize(None).unwrap() };
        let fonts = Fonts {
            text: "Segoe UI".into(),
            text_size: 15.0,
            code: "Consolas".into(),
            code_size: 13.0,
            scripts: ScriptFonts::new(&Settings::default()),
        };
        let code = CodeLook { numbers: true, wrap: true, indent: 4 };
        let print = Print { doc: plain_document("text"), base: None, fonts, code, is_plain: true, title: "cancel".into() };
        assert_eq!(super::print(&pdf_printer(), print).map_err(|error| error.code()), Ok(None));
    }

    /// Needs the PDF printer of Windows, which asks for a file four times: `cargo test a_pdf -- --ignored`.
    #[test]
    #[ignore]
    fn a_pdf_is_printed() {
        let base = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/files");
        let printer = pdf_printer();
        let script_fonts = vec![("tamil".to_string(), "Latha".to_string())];
        let settings = Settings { script_fonts, ..Settings::default() };
        let fonts = Fonts {
            text: "Segoe UI".into(),
            text_size: 15.0,
            code: "Consolas".into(),
            code_size: 13.0,
            scripts: ScriptFonts::new(&settings),
        };
        let code = CodeLook { numbers: true, wrap: true, indent: 4 };
        let markdown = std::fs::read_to_string(base.join("everything.md")).unwrap() + "\n\nதமிழ் எழுத்து\n";
        let line = |number| format!("{number}\tSome text that is so long that it has to go on in the next line of the page, here for number {number}\n");
        let long: String = (1..=70).map(line).collect();
        // A row and a picture that are higher than the page.
        let words = |count| (1..=count).map(|word| format!("word{word} ")).collect::<String>();
        let table = format!("| a | b |\n|---|---|\n| {} | {} **bold** |\n| next | row |\n", words(900), words(500));
        let tall = format!("# Row\n\n{table}\n\n## One\n\n### Two\n\n![tall](img/tall.png)\n\nAfter it\n");
        unsafe { OleInitialize(None).unwrap() };
        for (title, doc, is_plain, least) in [
            ("markdown", parse_with(&markdown, Syntax::default()), false, 3),
            ("a text with a name that is so long that there is no room for all of it at the bottom of the page, and more", plain_document(&long), true, 2),
            ("tall", parse_with(&tall, Syntax::default()), false, 4),
            ("empty", plain_document(""), true, 1),
        ] {
            let (base, fonts) = (Some(base.clone()), fonts.clone());
            let count = print(&printer, Print { doc, base, fonts, code, is_plain, title: title.into() }).unwrap().unwrap();
            assert!(count >= least, "{title}: {count}");
        }
    }
}
