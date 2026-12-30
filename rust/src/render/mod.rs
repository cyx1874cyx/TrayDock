pub mod icons_preset;

use crate::fs_service::wide_null;
use crate::icon_service::BgraImage;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{HWND, POINT, RECT, SIZE};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1CreateFactory, ID2D1DCRenderTarget, ID2D1Factory, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT, D2D1_EXTEND_MODE_CLAMP,
    D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_GAMMA_2_2, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_ROUNDED_RECT,
};
use windows::Win32::Graphics::DirectWrite::{
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat, IDWriteTextLayout,
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_PARAGRAPH_ALIGNMENT_CENTER,
    DWRITE_PARAGRAPH_ALIGNMENT_NEAR, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_LEADING,
    DWRITE_TEXT_METRICS, DWRITE_TRIMMING, DWRITE_TRIMMING_GRANULARITY_CHARACTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWRITE_WORD_WRAPPING_WRAP,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    CreateCompatibleDC, CreateDIBSection, DeleteDC, DeleteObject, GetDC, ReleaseDC, SelectObject,
    AC_SRC_ALPHA, AC_SRC_OVER, BITMAPINFO, BITMAPINFOHEADER, BI_RGB, BLENDFUNCTION, DIB_RGB_COLORS,
    HBITMAP, HDC, HGDIOBJ,
};
use windows::Win32::UI::WindowsAndMessaging::{UpdateLayeredWindow, ULW_ALPHA};

#[derive(Clone, Copy)]
pub struct Color {
    pub r: f32,
    pub g: f32,
    pub b: f32,
    pub a: f32,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: f32) -> Self {
        Self {
            r: r as f32 / 255.0,
            g: g as f32 / 255.0,
            b: b as f32 / 255.0,
            a,
        }
    }

    pub fn from_hex(hex: &str, a: f32) -> Self {
        let (r, g, b) = icons_preset::parse_hex_rgb(hex).unwrap_or((56, 189, 248));
        Self::rgba(r, g, b, a)
    }

    pub fn to_d2d(self) -> D2D1_COLOR_F {
        D2D1_COLOR_F {
            r: self.r,
            g: self.g,
            b: self.b,
            a: self.a,
        }
    }
}

pub struct RenderContext {
    pub d2d_factory: ID2D1Factory,
    pub dwrite_factory: IDWriteFactory,
}

impl RenderContext {
    pub fn new() -> windows::core::Result<Self> {
        unsafe {
            let d2d_factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let dwrite_factory: IDWriteFactory =
                DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            Ok(Self {
                d2d_factory,
                dwrite_factory,
            })
        }
    }

    pub fn make_text_format(
        &self,
        font_family: &str,
        size: f32,
        bold: bool,
        center_h: bool,
        center_v: bool,
        wrap: bool,
    ) -> Option<IDWriteTextFormat> {
        unsafe {
            let fam = wide_null(font_family);
            let locale = wide_null("zh-CN");
            let weight = if bold {
                DWRITE_FONT_WEIGHT_SEMI_BOLD
            } else {
                DWRITE_FONT_WEIGHT_NORMAL
            };
            let fmt = self
                .dwrite_factory
                .CreateTextFormat(
                    PCWSTR(fam.as_ptr()),
                    None,
                    weight,
                    DWRITE_FONT_STYLE_NORMAL,
                    DWRITE_FONT_STRETCH_NORMAL,
                    size,
                    PCWSTR(locale.as_ptr()),
                )
                .ok()?;
            let _ = fmt.SetTextAlignment(if center_h {
                DWRITE_TEXT_ALIGNMENT_CENTER
            } else {
                DWRITE_TEXT_ALIGNMENT_LEADING
            });
            let _ = fmt.SetParagraphAlignment(if center_v {
                DWRITE_PARAGRAPH_ALIGNMENT_CENTER
            } else {
                DWRITE_PARAGRAPH_ALIGNMENT_NEAR
            });
            let _ = fmt.SetWordWrapping(if wrap {
                DWRITE_WORD_WRAPPING_WRAP
            } else {
                DWRITE_WORD_WRAPPING_NO_WRAP
            });
            if let Ok(ellipsis) = self.dwrite_factory.CreateEllipsisTrimmingSign(&fmt) {
                let trimming = DWRITE_TRIMMING {
                    granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER,
                    delimiter: 0,
                    delimiterCount: 0,
                };
                let _ = fmt.SetTrimming(&trimming, &ellipsis);
            }
            Some(fmt)
        }
    }

    pub fn measure_text_height(
        &self,
        text: &str,
        max_width: f32,
        font_size: f32,
        max_lines: u32,
    ) -> f32 {
        let Some(fmt) = self.make_text_format(
            "Microsoft YaHei UI",
            font_size,
            false,
            true,
            false,
            max_lines > 1,
        ) else {
            return font_size * 1.35;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let max_h = font_size * 1.35 * (max_lines.max(1) as f32) + 2.0;
            if let Ok(layout) = self
                .dwrite_factory
                .CreateTextLayout(&wide, &fmt, max_width.max(10.0), max_h)
            {
                let mut metrics = DWRITE_TEXT_METRICS::default();
                if layout.GetMetrics(&mut metrics).is_ok() {
                    let line_h = font_size * 1.35;
                    let max_allowed = line_h * (max_lines.max(1) as f32);
                    return metrics.height.min(max_allowed).max(line_h);
                }
            }
        }
        font_size * 1.35
    }
}

pub struct LayeredSurface {
    hdc: HDC,
    hbmp: HBITMAP,
    old_obj: HGDIOBJ,
    rt: ID2D1DCRenderTarget,
    width: i32,
    height: i32,
}

impl LayeredSurface {
    pub fn new(ctx: &RenderContext) -> windows::core::Result<Self> {
        unsafe {
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            };
            let rt = ctx.d2d_factory.CreateDCRenderTarget(&props)?;
            let screen_dc = GetDC(HWND::default());
            let hdc = CreateCompatibleDC(screen_dc);
            let _ = ReleaseDC(HWND::default(), screen_dc);
            Ok(Self {
                hdc,
                hbmp: HBITMAP::default(),
                old_obj: HGDIOBJ::default(),
                rt,
                width: 0,
                height: 0,
            })
        }
    }

    fn ensure_size(&mut self, w: i32, h: i32) {
        let w = w.max(1);
        let h = h.max(1);
        if self.width == w && self.height == h && !self.hbmp.0.is_null() {
            return;
        }
        unsafe {
            if !self.hbmp.0.is_null() {
                SelectObject(self.hdc, self.old_obj);
                let _ = DeleteObject(self.hbmp);
                self.hbmp = HBITMAP::default();
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB.0,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            if let Ok(hbmp) =
                CreateDIBSection(self.hdc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0)
            {
                self.old_obj = SelectObject(self.hdc, hbmp);
                self.hbmp = hbmp;
                self.width = w;
                self.height = h;
            }
        }
    }

    pub fn begin(&mut self, w: i32, h: i32) -> bool {
        self.ensure_size(w, h);
        if self.hbmp.0.is_null() {
            return false;
        }
        unsafe {
            let rc = RECT {
                left: 0,
                top: 0,
                right: self.width,
                bottom: self.height,
            };
            if self.rt.BindDC(self.hdc, &rc).is_err() {
                return false;
            }
            self.rt.BeginDraw();
            self.rt.Clear(Some(&D2D1_COLOR_F {
                r: 0.0,
                g: 0.0,
                b: 0.0,
                a: 0.0,
            }));
            true
        }
    }

    pub fn end_and_present(
        &self,
        hwnd: HWND,
        pos_x: i32,
        pos_y: i32,
        master_alpha: u8,
    ) {
        unsafe {
            let _ = self.rt.EndDraw(None, None);
            let pt_dst = POINT { x: pos_x, y: pos_y };
            let size = SIZE {
                cx: self.width,
                cy: self.height,
            };
            let pt_src = POINT { x: 0, y: 0 };
            let blend = BLENDFUNCTION {
                BlendOp: AC_SRC_OVER as u8,
                BlendFlags: 0,
                SourceConstantAlpha: master_alpha,
                AlphaFormat: AC_SRC_ALPHA as u8,
            };
            let screen_dc = GetDC(HWND::default());
            let _ = UpdateLayeredWindow(
                hwnd,
                screen_dc,
                Some(&pt_dst),
                Some(&size),
                self.hdc,
                Some(&pt_src),
                windows::Win32::Foundation::COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            );
            let _ = ReleaseDC(HWND::default(), screen_dc);
        }
    }

    pub fn fill_rounded_rect(&self, x: f32, y: f32, w: f32, h: f32, r: f32, color: Color) {
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&color.to_d2d(), None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + w,
                        bottom: y + h,
                    },
                    radiusX: r,
                    radiusY: r,
                };
                self.rt.FillRoundedRectangle(&rr, &brush);
            }
        }
    }

    pub fn stroke_rounded_rect(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        color: Color,
        stroke_width: f32,
    ) {
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&color.to_d2d(), None) {
                let rr = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + stroke_width * 0.5,
                        top: y + stroke_width * 0.5,
                        right: x + w - stroke_width * 0.5,
                        bottom: y + h - stroke_width * 0.5,
                    },
                    radiusX: r,
                    radiusY: r,
                };
                self.rt
                    .DrawRoundedRectangle(&rr, &brush, stroke_width, None);
            }
        }
    }

    pub fn fill_glass_capsule(
        &self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        surface_alpha: f32,
        drop_active: bool,
        accent_hex: &str,
        acrylic_mode: bool,
    ) {
        if !acrylic_mode {
            // Soft multi-layer ambient shadow
            for (spread, dy, a) in [(7.0, 5.0, 0.08), (4.0, 3.0, 0.14), (2.0, 1.5, 0.18)] {
                self.fill_rounded_rect(
                    x - spread,
                    y - spread + dy,
                    w + spread * 2.0,
                    h + spread * 2.0,
                    radius + spread * 0.7,
                    Color::rgba(0, 0, 0, a),
                );
            }
        }

        // Base dark glass fill (lighter tint when Win11 native Acrylic backdrop is behind)
        let fill_alpha = if acrylic_mode {
            ((surface_alpha - 0.45).max(0.0) * 0.55 + 0.12).clamp(0.10, 0.46)
        } else {
            surface_alpha.clamp(0.45, 0.98)
        };
        self.fill_rounded_rect(x, y, w, h, radius, Color::rgba(20, 22, 28, fill_alpha));

        // Diagonal specular highlight sheen matching common.css .glass-panel
        unsafe {
            let top_sheen = if acrylic_mode { 0.11 } else { 0.075 };
            let bot_shade = if acrylic_mode { 0.06 } else { 0.14 };
            let stops = [
                D2D1_GRADIENT_STOP {
                    position: 0.0,
                    color: Color::rgba(255, 255, 255, top_sheen).to_d2d(),
                },
                D2D1_GRADIENT_STOP {
                    position: 0.42,
                    color: Color::rgba(255, 255, 255, 0.015).to_d2d(),
                },
                D2D1_GRADIENT_STOP {
                    position: 1.0,
                    color: Color::rgba(0, 0, 0, bot_shade).to_d2d(),
                },
            ];
            if let Ok(coll) =
                self.rt
                    .CreateGradientStopCollection(&stops, D2D1_GAMMA_2_2, D2D1_EXTEND_MODE_CLAMP)
            {
                let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                    startPoint: D2D_POINT_2F { x, y },
                    endPoint: D2D_POINT_2F {
                        x: x + w * 0.65,
                        y: y + h,
                    },
                };
                if let Ok(brush) = self.rt.CreateLinearGradientBrush(&props, None, &coll) {
                    let rr = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x,
                            top: y,
                            right: x + w,
                            bottom: y + h,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    };
                    self.rt.FillRoundedRectangle(&rr, &brush);
                }
            }
        }

        // Border
        let border_col = if drop_active {
            Color::from_hex(accent_hex, 0.85)
        } else if acrylic_mode {
            Color::rgba(255, 255, 255, 0.18)
        } else {
            Color::rgba(255, 255, 255, 0.13)
        };
        self.stroke_rounded_rect(x, y, w, h, radius, border_col, if drop_active { 1.6 } else { 1.0 });
    }

    pub fn draw_line(&self, x1: f32, y1: f32, x2: f32, y2: f32, color: Color, width: f32) {
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&color.to_d2d(), None) {
                self.rt.DrawLine(
                    D2D_POINT_2F { x: x1, y: y1 },
                    D2D_POINT_2F { x: x2, y: y2 },
                    &brush,
                    width,
                    None,
                );
            }
        }
    }

    pub fn draw_bgra(&self, img: &BgraImage, x: f32, y: f32, w: f32, h: f32, opacity: f32) {
        if img.width == 0 || img.height == 0 || img.data.is_empty() {
            return;
        }
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
            };
            let size = D2D_SIZE_U {
                width: img.width,
                height: img.height,
            };
            if let Ok(bmp) = self.rt.CreateBitmap(
                size,
                Some(img.data.as_ptr() as *const _),
                img.width * 4,
                &props,
            ) {
                let dst = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
                self.rt.DrawBitmap(
                    &bmp,
                    Some(&dst),
                    opacity,
                    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                    None,
                );
            }
        }
    }

    pub fn push_clip(&self, x: f32, y: f32, w: f32, h: f32) {
        unsafe {
            self.rt.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
    }

    pub fn pop_clip(&self) {
        unsafe {
            self.rt.PopAxisAlignedClip();
        }
    }

    pub fn draw_text(
        &self,
        ctx: &RenderContext,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        font_size: f32,
        color: Color,
        bold: bool,
        center_h: bool,
        center_v: bool,
        wrap: bool,
    ) {
        let Some(fmt) =
            ctx.make_text_format("Microsoft YaHei UI", font_size, bold, center_h, center_v, wrap)
        else {
            return;
        };
        let wide: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&color.to_d2d(), None) {
                let layout: Result<IDWriteTextLayout, _> = ctx
                    .dwrite_factory
                    .CreateTextLayout(&wide, &fmt, w.max(1.0), h.max(1.0));
                if let Ok(layout) = layout {
                    self.rt.DrawTextLayout(
                        D2D_POINT_2F { x, y },
                        &layout,
                        &brush,
                        D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    );
                }
            }
        }
    }

    pub fn draw_fluent_icon(
        &self,
        ctx: &RenderContext,
        glyph: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        font_size: f32,
        color: Color,
    ) {
        let Some(fmt) =
            ctx.make_text_format("Segoe Fluent Icons", font_size, false, true, true, false)
        else {
            return;
        };
        let wide: Vec<u16> = glyph.encode_utf16().collect();
        unsafe {
            if let Ok(brush) = self.rt.CreateSolidColorBrush(&color.to_d2d(), None) {
                let rc = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w,
                    bottom: y + h,
                };
                self.rt.DrawText(
                    &wide,
                    &fmt,
                    &rc,
                    &brush,
                    D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT,
                    windows::Win32::Graphics::DirectWrite::DWRITE_MEASURING_MODE_NATURAL,
                );
            }
        }
    }
}

impl Drop for LayeredSurface {
    fn drop(&mut self) {
        unsafe {
            if !self.hbmp.0.is_null() {
                SelectObject(self.hdc, self.old_obj);
                let _ = DeleteObject(self.hbmp);
            }
            if !self.hdc.0.is_null() {
                let _ = DeleteDC(self.hdc);
            }
        }
    }
}
