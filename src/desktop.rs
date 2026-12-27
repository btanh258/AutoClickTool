use crate::{App, Event, frame, update};
use egui_software_backend::{BufferMutRef, ColorFieldOrder, EguiSoftwareRender};
use std::{error::Error, num::NonZeroU32, rc::Rc, time::Instant};
use windows_sys::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromWindow,
};
use winit::{
    application::ApplicationHandler,
    dpi::PhysicalPosition,
    event::WindowEvent,
    event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy, OwnedDisplayHandle},
    platform::windows::WindowExtWindows,
    raw_window_handle::{HasWindowHandle, RawWindowHandle},
    window::{Window, WindowId},
};

type Result<T> = std::result::Result<T, Box<dyn Error>>;
type Surface = softbuffer::Surface<OwnedDisplayHandle, Rc<Window>>;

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
                .with_min_inner_size([448.0, 390.0])
                .with_icon(egui::IconData {
                    rgba: icon.as_raw().clone(),
                    width: icon.width(),
                    height: icon.height(),
                }),
        )?);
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
            renderer: EguiSoftwareRender::new(ColorFieldOrder::Bgra),
            textures: egui::TexturesDelta::default(),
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
        if self.frame_scale != output.pixels_per_point {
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
        let background = self.ctx.style().visuals.panel_fill;
        pixels.fill(u32::from_le_bytes([
            background.b(),
            background.g(),
            background.r(),
            0,
        ]));
        let mut buffer = BufferMutRef::new(
            bytemuck::cast_slice_mut(&mut pixels),
            size.width as usize,
            size.height as usize,
        );
        let geometry = self.ctx.tessellate(output.shapes, output.pixels_per_point);
        self.renderer.render(
            &mut buffer,
            &geometry,
            &std::mem::take(&mut self.textures),
            output.pixels_per_point,
        );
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
