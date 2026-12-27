use crate::{App, Event, WINDOWS_ICON_ID, frame, update};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::{error::Error, num::NonZeroU32, rc::Rc, time::Instant};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle},
    platform::windows::{IconExtWindows, WindowExtWindows},
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Icon, Window, WindowId},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Surface = softbuffer::Surface<OwnedDisplayHandle, Rc<Window>>;

// Return the physical scanlines touched by either the old or new shapes.
// Include a margin for antialiasing and pixel rounding at fractional DPI.
fn changed_rows(
    old: &[egui::epaint::ClippedShape],
    new: &[egui::epaint::ClippedShape],
    scale: f32,
    height: usize,
) -> std::ops::Range<usize> {
    if old.len() != new.len() {
        return 0..height;
    }
    let mut bounds = egui::Rect::NOTHING;
    for (a, b) in old.iter().zip(new) {
        if a != b {
            // At fractional DPI, clipping through antialiased edges can change
            // their rounding. Repaint in full, but still skip identical frames.
            if scale.fract() != 0.0 {
                return 0..height;
            }
            bounds |= a.shape.visual_bounding_rect();
            bounds |= b.shape.visual_bounding_rect();
        }
    }
    if bounds == egui::Rect::NOTHING {
        return 0..0;
    }
    let start = (bounds.top() * scale - 4.0).floor() as usize;
    let end = (bounds.bottom() * scale + 4.0).ceil() as usize;
    start.min(height)..end.min(height)
}

struct Desktop {
    proxy: EventLoopProxy<Event>,
    icon: Option<image::RgbaImage>,
    session: Option<Session>,
    error: Option<Box<dyn Error>>,
}

struct Session {
    app: App,
    window: Rc<Window>,
    ctx: egui::Context,
    input: egui_winit::State,
    display: softbuffer::Context<OwnedDisplayHandle>,
    surface: Option<Surface>,
    renderer: EguiSoftwareRender,
    textures: egui::TexturesDelta,
    last_shapes: Vec<egui::epaint::ClippedShape>,
    repaint_at: Option<Instant>,
    frame_scale: f32,
    started: bool,
}

impl Session {
    fn open(
        event_loop: &ActiveEventLoop,
        icon: image::RgbaImage,
        proxy: EventLoopProxy<Event>,
    ) -> Result<Self> {
        let ctx = egui::Context::default();
        let window = Rc::new(egui_winit::create_window(
            &ctx,
            event_loop,
            &egui::ViewportBuilder::default()
                .with_title(format!("AutoClickTool {}", update::VERSION))
                .with_decorations(false)
                .with_visible(false)
                .with_inner_size([820.0, 550.0])
                .with_min_inner_size([448.0, 390.0]),
        )?);
        let load_icon = |size: f64| {
            let side = (size * window.scale_factor()).round() as u32;
            Icon::from_resource(WINDOWS_ICON_ID, Some(PhysicalSize::new(side, side)))
        };
        window.set_window_icon(Some(load_icon(16.0)?));
        window.set_taskbar_icon(Some(load_icon(32.0)?));
        window.set_undecorated_shadow(true);
        let input = egui_winit::State::new(
            ctx.clone(),
            egui::ViewportId::ROOT,
            window.as_ref(),
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );
        let display = softbuffer::Context::new(event_loop.owned_display_handle())?;
        let app = App::new(&ctx, window.clone(), icon, proxy)?;
        center_on_monitor(&window);
        window.set_visible(true);
        window.request_redraw();
        Ok(Self {
            app,
            window,
            ctx,
            input,
            display,
            surface: None,
            // The Win32 surface already retains the last frame. Don't keep a second
            // canvas and per-primitive bitmaps, especially for maximized windows.
            renderer: EguiSoftwareRender::new(ColorFieldOrder::Bgra).with_caching(false),
            textures: egui::TexturesDelta::default(),
            last_shapes: Vec::new(),
            repaint_at: None,
            frame_scale: 0.0,
            started: false,
        })
    }

    fn redraw(&mut self) -> Result<()> {
        // A hidden tray window has no framebuffer and never runs the UI pass.
        if self.app.hidden {
            return Ok(());
        }
        let size = self.window.inner_size();
        let (Some(width), Some(height)) =
            (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
        else {
            return Ok(());
        };
        let raw = self.input.egui_input_mut();
        egui_winit::update_viewport_info(
            raw.viewports.entry(egui::ViewportId::ROOT).or_default(),
            &self.ctx,
            &self.window,
            !self.started,
        );
        let raw = self.input.take_egui_input(&self.window);
        let output = self.ctx.run(raw, |ctx| self.app.render(ctx));
        let scale_changed = self.frame_scale != output.pixels_per_point;
        if scale_changed {
            frame::install(&self.window, output.pixels_per_point)?;
            self.frame_scale = output.pixels_per_point;
        }
        self.input
            .handle_platform_output(&self.window, output.platform_output);
        self.textures.append(output.textures_delta);
        if self.app.hidden {
            return Ok(());
        }
        let surface = match &mut self.surface {
            Some(surface) => surface,
            None => self.surface.insert(softbuffer::Surface::new(
                &self.display,
                self.window.clone(),
            )?),
        };
        surface.resize(width, height)?;
        let mut pixels = surface.buffer_mut()?;
        // Pointer motion often leaves the UI unchanged. Still present on WM_PAINT,
        // but only reuse pixels from the immediately preceding frame.
        let rows = if pixels.age() != 1 || scale_changed || !self.textures.is_empty() {
            0..size.height as usize
        } else {
            changed_rows(
                &self.last_shapes,
                &output.shapes,
                self.frame_scale,
                size.height as usize,
            )
        };
        if !rows.is_empty() {
            let stride = size.width as usize;
            // Clip the top in egui and the bottom by bounding the backing slice.
            // This keeps the mesh coordinates in the original window space.
            let data = &mut pixels[..rows.end * stride];
            let background = self.ctx.style().visuals.panel_fill;
            data[rows.start * stride..].fill(u32::from_le_bytes([
                background.b(),
                background.g(),
                background.r(),
                0,
            ]));
            let mut buffer = BufferMutRef::new(bytemuck::cast_slice_mut(data), stride, rows.end);
            self.last_shapes.clone_from(&output.shapes);
            let mut geometry = self.ctx.tessellate(output.shapes, output.pixels_per_point);
            let top = rows.start as f32 / self.frame_scale;
            for job in &mut geometry {
                job.clip_rect.min.y = job.clip_rect.min.y.max(top);
            }
            self.renderer.render(
                &mut buffer,
                &geometry,
                &std::mem::take(&mut self.textures),
                output.pixels_per_point,
            );
        }
        self.window.pre_present_notify();
        pixels.present()?;

        let delay = output.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
        self.repaint_at = Instant::now().checked_add(delay);
        if !self.started {
            self.started = true;
            update::acknowledge();
        }
        Ok(())
    }

    fn wait(&mut self, event_loop: &ActiveEventLoop) {
        if !self.app.background() {
            event_loop.exit();
            return;
        }
        if self.app.hidden {
            self.surface = None;
            self.last_shapes.clear();
            self.repaint_at = None;
        }
        if self.repaint_at.is_some_and(|time| time <= Instant::now()) {
            self.repaint_at = None;
            self.window.request_redraw();
        }
        let next = [self.repaint_at, self.app.update_deadline()]
            .into_iter()
            .flatten()
            .min();
        event_loop.set_control_flow(next.map_or(ControlFlow::Wait, ControlFlow::WaitUntil));
    }
}

fn center_on_monitor(window: &Window) {
    let Ok(handle) = window.window_handle() else {
        return;
    };
    let RawWindowHandle::Win32(handle) = handle.as_raw() else {
        return;
    };
    let mut info = MONITORINFO {
        cbSize: size_of::<MONITORINFO>() as u32,
        rcMonitor: Default::default(),
        rcWork: Default::default(),
        dwFlags: 0,
    };
    // The window owns the HWND and remains alive throughout these calls.
    let monitor = unsafe { MonitorFromWindow(handle.hwnd.get() as _, MONITOR_DEFAULTTONEAREST) };
    if unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        let area = info.rcWork;
        let size = window.outer_size();
        let x = area.left + (area.right - area.left - size.width as i32).max(0) / 2;
        let y = area.top + (area.bottom - area.top - size.height as i32).max(0) / 2;
        window.set_outer_position(PhysicalPosition::new(x, y));
    }
}

impl ApplicationHandler<Event> for Desktop {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(icon) = self.icon.take() {
            match Session::open(event_loop, icon, self.proxy.clone()) {
                Ok(session) => self.session = Some(session),
                Err(error) => {
                    self.error = Some(error);
                    event_loop.exit();
                }
            }
        }
    }

    fn user_event(&mut self, _event_loop: &ActiveEventLoop, event: Event) {
        if let Some(session) = &mut self.session {
            session.app.handle(event);
            if !session.app.hidden {
                session.window.request_redraw();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let Some(session) = &mut self.session else {
            return;
        };
        if id != session.window.id() {
            return;
        }
        if !session.app.hidden
            && (matches!(event, WindowEvent::CloseRequested)
                || session.window.is_minimized() == Some(true))
        {
            session.app.save_config();
            session.app.hide();
        }
        if matches!(event, WindowEvent::RedrawRequested) {
            if let Err(error) = session.redraw() {
                self.error = Some(error);
                event_loop.exit();
            }
        } else if session
            .input
            .on_window_event(&session.window, &event)
            .repaint
            && !session.app.hidden
        {
            session.window.request_redraw();
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(session) = &mut self.session {
            session.wait(event_loop);
        }
    }
}

pub fn run(icon: image::RgbaImage) -> Result<()> {
    let event_loop = EventLoop::<Event>::with_user_event().build()?;
    let mut desktop = Desktop {
        proxy: event_loop.create_proxy(),
        icon: Some(icon),
        session: None,
        error: None,
    };
    event_loop.run_app(&mut desktop)?;
    desktop.error.map_or(Ok(()), Err)
}

#[cfg(test)]
mod tests {
    use super::changed_rows;
    use egui::{Color32, Rect, Shape, epaint::ClippedShape, pos2, vec2};

    fn block(top: f32) -> ClippedShape {
        ClippedShape {
            clip_rect: Rect::EVERYTHING,
            shape: Shape::rect_filled(
                Rect::from_min_size(pos2(10.0, top), vec2(80.0, 10.0)),
                0.0,
                Color32::WHITE,
            ),
        }
    }

    #[test]
    fn redraw_includes_both_positions_and_skips_unchanged_rows() {
        let old = [block(0.0), block(20.0)];
        let new = [block(0.0), block(50.0)];
        assert!(changed_rows(&old, &old, 1.25, 100).is_empty());
        assert_eq!(changed_rows(&old, &new, 1.25, 100), 0..100);
        assert_eq!(changed_rows(&old, &new, 2.0, 150), 36..124);
        assert_eq!(changed_rows(&new, &old, 2.0, 150), 36..124);
        assert_eq!(changed_rows(&new, &[], 1.25, 100), 0..100);
        assert_eq!(
            changed_rows(&[block(-5.0)], &[block(98.0)], 1.0, 100),
            0..100
        );
    }
}
