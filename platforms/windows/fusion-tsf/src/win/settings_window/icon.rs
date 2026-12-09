use windows::Win32::Foundation::{E_FAIL, HMODULE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Direct2D::{ID2D1Bitmap, ID2D1RenderTarget};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::UI::HiDpi::GetSystemMetricsForDpi;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{Error, PCWSTR, Result};

const BRAND_GROUP: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

pub(super) struct IconHandle(pub(super) HICON);

impl Drop for IconHandle {
    fn drop(&mut self) {
        let _ = unsafe { DestroyIcon(self.0) };
    }
}

pub(super) struct WindowIcons {
    pub(super) large: IconHandle,
    pub(super) small: IconHandle,
}

impl WindowIcons {
    pub(super) fn load(dpi: u32) -> Result<Self> {
        let module = ResourceModule::current()?;
        let load = |x, y| {
            let width = unsafe { GetSystemMetricsForDpi(x, dpi) };
            let height = unsafe { GetSystemMetricsForDpi(y, dpi) };
            let (image, _) = module.frame(width as u32)?;
            IconHandle::create(image, width, height)
        };
        Ok(Self {
            large: load(SM_CXICON, SM_CYICON)?,
            small: load(SM_CXSMICON, SM_CYSMICON)?,
        })
    }

    pub(super) fn apply(&self, hwnd: HWND) {
        for (kind, icon) in [(ICON_BIG, &self.large), (ICON_SMALL, &self.small)] {
            unsafe {
                SendMessageW(
                    hwnd,
                    WM_SETICON,
                    Some(WPARAM(kind as usize)),
                    Some(LPARAM(icon.0.0 as isize)),
                );
            }
        }
    }
}

struct ResourceModule(HMODULE);

impl ResourceModule {
    fn current() -> Result<Self> {
        let mut module = HMODULE::default();
        // This code can run in the settings EXE or inside the TSF DLL in a host process.
        unsafe {
            GetModuleHandleExW(
                GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS
                    | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                PCWSTR(Self::current as *const () as *const u16),
                &mut module,
            )?;
        }
        Ok(Self(module))
    }

    fn data(&self, kind: PCWSTR, id: PCWSTR) -> Result<&[u8]> {
        let module = Some(self.0);
        unsafe {
            let entry = FindResourceW(module, id, kind);
            if entry.is_invalid() {
                return Err(Error::from_thread());
            }
            let data = LockResource(LoadResource(module, entry)?);
            if data.is_null() {
                return Err(E_FAIL.into());
            }
            Ok(std::slice::from_raw_parts(
                data.cast(),
                SizeofResource(module, entry) as usize,
            ))
        }
    }

    fn frame(&self, pixels: u32) -> Result<(&[u8], u32)> {
        let group = self.data(RT_GROUP_ICON, BRAND_GROUP)?;
        let (id, size) = nearest_frame(group, pixels).ok_or(E_FAIL)?;
        let image = self.data(
            RT_ICON,
            PCWSTR(std::ptr::without_provenance(usize::from(id))),
        )?;
        Ok((image, size))
    }
}

impl IconHandle {
    fn create(image: &[u8], width: i32, height: i32) -> Result<Self> {
        // User32 handles PNG icon resources even in hosts without a Common Controls v6 manifest.
        unsafe { CreateIconFromResourceEx(image, true, 0x0003_0000, width, height, IMAGE_FLAGS(0)) }
            .map(Self)
    }
}

fn nearest_frame(group: &[u8], pixels: u32) -> Option<(u16, u32)> {
    let (frames, []) = group.get(6..)?.as_chunks::<14>() else {
        return None;
    };
    frames
        .iter()
        .map(|entry| {
            let size = if entry[0] == 0 {
                256
            } else {
                u32::from(entry[0])
            };
            (u16::from_le_bytes([entry[12], entry[13]]), size)
        })
        .min_by_key(|&(_, size)| (size.abs_diff(pixels), size < pixels))
}

fn brand_bitmap(target: &ID2D1RenderTarget, pixels: u32) -> Result<ID2D1Bitmap> {
    let module = ResourceModule::current()?;
    let (image, size) = module.frame(pixels)?;
    let icon = IconHandle::create(image, size as i32, size as i32)?;

    unsafe {
        let factory: IWICImagingFactory =
            CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let bitmap = factory.CreateBitmapFromHICON(icon.0)?;
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &bitmap,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None::<&IWICPalette>,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        if size == pixels {
            return target.CreateBitmapFromWicBitmap(&converter, None);
        }
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(
            &converter,
            pixels,
            pixels,
            WICBitmapInterpolationModeHighQualityCubic,
        )?;
        target.CreateBitmapFromWicBitmap(&scaler, None)
    }
}

#[derive(Default)]
pub(super) struct BrandBitmaps {
    target: Option<ID2D1RenderTarget>,
    sizes: Vec<(u32, ID2D1Bitmap)>,
}

impl BrandBitmaps {
    pub(super) fn get(&mut self, target: &ID2D1RenderTarget, pixels: u32) -> Result<ID2D1Bitmap> {
        // Direct2D bitmaps belong to their render target, including after device loss.
        if self.target.as_ref() != Some(target) {
            self.sizes.clear();
            self.target = Some(target.clone());
        }
        if let Some((_, bitmap)) = self.sizes.iter().find(|(size, _)| *size == pixels) {
            return Ok(bitmap.clone());
        }
        let bitmap = brand_bitmap(target, pixels)?;
        self.sizes.push((pixels, bitmap.clone()));
        Ok(bitmap)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brand_uses_the_nearest_frame_and_prefers_downscaling_on_a_tie() {
        let module = ResourceModule::current().unwrap();
        let group = module.data(RT_GROUP_ICON, BRAND_GROUP).unwrap();
        for (pixels, expected) in [
            (40, 40),
            (48, 48),
            (54, 48),
            (56, 64),
            (60, 64),
            (72, 64),
            (256, 256),
        ] {
            assert_eq!(nearest_frame(group, pixels).unwrap().1, expected);
        }
    }
}
