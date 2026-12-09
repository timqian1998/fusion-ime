use std::ptr::null_mut;

use windows::Win32::Foundation::{COLORREF, E_FAIL, RECT};
use windows::Win32::Graphics::Gdi::HDC;
use windows::Win32::Graphics::GdiPlus::{
    FillModeAlternate, GdipAddPathArcI, GdipClosePathFigure, GdipCreateFromHDC, GdipCreatePath,
    GdipCreatePen1, GdipCreateSolidFill, GdipDeleteBrush, GdipDeleteGraphics, GdipDeletePath,
    GdipDeletePen, GdipDrawLines, GdipFillPath, GdipSetPenEndCap, GdipSetPenLineJoin,
    GdipSetPenStartCap, GdipSetPixelOffsetMode, GdipSetSmoothingMode, GdiplusShutdown,
    GdiplusStartup, GdiplusStartupInput, GpBrush, GpGraphics, LineCapRound, LineJoinRound,
    Ok as GDIP_OK, PixelOffsetModeHalf, PointF, SmoothingModeAntiAlias8x8, Status, UnitPixel,
};
use windows::core::Result;

fn check(status: Status) -> Result<()> {
    if status == GDIP_OK {
        Ok(())
    } else {
        Err(E_FAIL.into())
    }
}

pub(super) struct GdiPlus(usize);

impl GdiPlus {
    pub fn new() -> Result<Self> {
        let mut token = 0;
        let input = GdiplusStartupInput {
            GdiplusVersion: 1,
            ..Default::default()
        };
        check(unsafe { GdiplusStartup(&mut token, &input, null_mut()) })?;
        Ok(Self(token))
    }

    pub fn graphics(&self, dc: HDC) -> Result<Shapes<'_>> {
        let mut graphics = null_mut();
        check(unsafe { GdipCreateFromHDC(dc, &mut graphics) })?;
        let shapes = Shapes {
            graphics,
            _gdiplus: self,
        };
        check(unsafe { GdipSetSmoothingMode(graphics, SmoothingModeAntiAlias8x8) })?;
        check(unsafe { GdipSetPixelOffsetMode(graphics, PixelOffsetModeHalf) })?;
        Ok(shapes)
    }
}

impl Drop for GdiPlus {
    fn drop(&mut self) {
        unsafe { GdiplusShutdown(self.0) };
    }
}

pub(super) struct Shapes<'a> {
    graphics: *mut GpGraphics,
    _gdiplus: &'a GdiPlus,
}

impl Drop for Shapes<'_> {
    fn drop(&mut self) {
        unsafe { GdipDeleteGraphics(self.graphics) };
    }
}

impl Shapes<'_> {
    pub fn rounded_rect(&self, rect: RECT, color: COLORREF, diameter: i32) -> Result<()> {
        let width = rect.right - rect.left;
        let height = rect.bottom - rect.top;
        let diameter = diameter.min(width).min(height);
        if diameter <= 0 {
            return Ok(());
        }
        let mut brush = null_mut();
        unsafe {
            check(GdipCreateSolidFill(argb(color), &mut brush))?;
            let result = self.fill_rounded(rect, diameter, brush.cast());
            GdipDeleteBrush(brush.cast());
            result
        }
    }

    fn fill_rounded(&self, rect: RECT, diameter: i32, brush: *mut GpBrush) -> Result<()> {
        let mut path = null_mut();
        unsafe {
            check(GdipCreatePath(FillModeAlternate, &mut path))?;
            let result = (|| {
                for (x, y, angle) in [
                    (rect.left, rect.top, 180),
                    (rect.right - diameter, rect.top, 270),
                    (rect.right - diameter, rect.bottom - diameter, 0),
                    (rect.left, rect.bottom - diameter, 90),
                ] {
                    check(GdipAddPathArcI(
                        path,
                        x,
                        y,
                        diameter,
                        diameter,
                        angle as f32,
                        90.0,
                    ))?;
                }
                check(GdipClosePathFigure(path))?;
                check(GdipFillPath(self.graphics, brush, path))
            })();
            GdipDeletePath(path);
            result
        }
    }

    pub fn chevron(&self, area: RECT, next: bool, color: COLORREF) -> Result<()> {
        let height = (area.bottom - area.top) as f32;
        if area.right - area.left < (height * 0.45).ceil() as i32 {
            return Ok(());
        }
        let x = (area.left + area.right) as f32 * 0.5;
        let y = (area.top + area.bottom) as f32 * 0.5;
        let dx = height * if next { 0.10 } else { -0.10 };
        let dy = height * 0.16;
        let points = [
            PointF {
                X: x - dx,
                Y: y - dy,
            },
            PointF { X: x + dx, Y: y },
            PointF {
                X: x - dx,
                Y: y + dy,
            },
        ];
        let mut pen = null_mut();
        unsafe {
            check(GdipCreatePen1(
                argb(color),
                (height * 0.07).max(1.0),
                UnitPixel,
                &mut pen,
            ))?;
            let result = (|| {
                check(GdipSetPenStartCap(pen, LineCapRound))?;
                check(GdipSetPenEndCap(pen, LineCapRound))?;
                check(GdipSetPenLineJoin(pen, LineJoinRound))?;
                check(GdipDrawLines(
                    self.graphics,
                    pen,
                    points.as_ptr(),
                    points.len() as i32,
                ))
            })();
            GdipDeletePen(pen);
            result
        }
    }
}

fn argb(color: COLORREF) -> u32 {
    let color = color.0;
    0xff000000 | ((color & 0xff) << 16) | (color & 0xff00) | ((color >> 16) & 0xff)
}
