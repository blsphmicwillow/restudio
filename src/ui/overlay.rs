//! Small see-through windows of ours that lie over a Studio window. Each belongs
//! to Studio's window, so the desktop keeps it right above Studio and below
//! everything else.

use std::os::fd::AsRawFd;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use x11rb::connection::Connection;
use x11rb::properties::{WmHints, WmSizeHints, WmSizeHintsSpecification};
use x11rb::protocol::Event;
use x11rb::protocol::shape::{ConnectionExt as _, SK, SO};
use x11rb::protocol::xproto::*;
use x11rb::rust_connection::RustConnection;
use x11rb::wrapper::ConnectionExt as _;

x11rb::atom_manager! {
    Atoms: AtomsCookie {
        _NET_CLIENT_LIST,
        _NET_WM_STATE,
        _NET_WM_STATE_SKIP_TASKBAR,
        _NET_WM_STATE_SKIP_PAGER,
        _KDE_NET_WM_STATE_SKIP_SWITCHER,
        _NET_WM_USER_TIME,
        _MOTIF_WM_HINTS,
    }
}

const CLASS: &[u8] = b"robloxstudiobeta.exe";

pub struct Desk {
    x: RustConnection,
    root: Window,
    atoms: Atoms,
    visual: Visualid,
    colormap: Colormap,
}

/// A window of ours, and the place in Studio's window where it lies.
pub struct Overlay {
    pub window: Window,
    pub studio: Window,
    pub at: (i16, i16),
    pub size: (u16, u16),
}

impl Desk {
    /// Nothing on a display without transparency.
    pub fn open() -> Result<Option<Self>> {
        let (x, screen) = x11rb::connect(None)?;
        let screen = x.setup().roots[screen].clone();
        let atoms = Atoms::new(&x)?.reply()?;
        let Some(visual) = screen
            .allowed_depths
            .iter()
            .filter(|d| d.depth == 32)
            .flat_map(|d| &d.visuals)
            .find(|v| v.class == VisualClass::TRUE_COLOR && v.red_mask == 0xff_0000)
            .map(|v| v.visual_id)
        else {
            return Ok(None);
        };
        let colormap = x.generate_id()?;
        x.create_colormap(ColormapAlloc::NONE, colormap, screen.root, visual)?;
        Ok(Some(Self {
            x,
            root: screen.root,
            atoms,
            visual,
            colormap,
        }))
    }

    /// Studio's windows whose title fits.
    pub fn studio_windows(&self, title: fn(&[u8]) -> bool) -> Result<Vec<Window>> {
        let list = self.atoms._NET_CLIENT_LIST;
        let windows = self
            .x
            .get_property(false, self.root, list, AtomEnum::WINDOW, 0, 4096)?
            .reply()?;
        let has = |w, name: AtomEnum, wanted: fn(&[u8]) -> bool| {
            self.x
                .get_property(false, w, name, AtomEnum::ANY, 0, 256)
                .is_ok_and(|c| c.reply().is_ok_and(|p| wanted(&p.value)))
        };
        Ok(windows
            .value32()
            .into_iter()
            .flatten()
            .filter(|&w| {
                has(w, AtomEnum::WM_CLASS, |v| v.starts_with(CLASS))
                    && has(w, AtomEnum::WM_NAME, title)
            })
            .collect())
    }

    pub fn size(&self, w: Window) -> Result<(u16, u16)> {
        let shape = self.x.get_geometry(w)?.reply()?;
        Ok((shape.width, shape.height))
    }

    /// Red, green and blue of an area of a window.
    pub fn pixels(&self, w: Window, a: Rectangle) -> Result<Vec<[u8; 3]>> {
        let image = self
            .x
            .get_image(ImageFormat::Z_PIXMAP, w, a.x, a.y, a.width, a.height, !0)?
            .reply()?;
        let (pixels, rest) = image.data.as_chunks::<4>();
        ensure!(
            rest.is_empty() && pixels.len() == usize::from(a.width) * usize::from(a.height),
            "the window has an unexpected pixel format"
        );
        Ok(pixels.iter().map(|p| [p[2], p[1], p[0]]).collect())
    }

    /// Lays a window over Studio's. Without `clickable` the pointer goes
    /// through it, to what Studio has there.
    pub fn cover(
        &self,
        studio: Window,
        at: (i16, i16),
        size: (u16, u16),
        class: &str,
        clickable: bool,
        picture: &[u8],
    ) -> Result<Overlay> {
        let (x, atoms) = (&self.x, &self.atoms);
        let window = x.generate_id()?;
        let overlay = Overlay {
            window,
            studio,
            at,
            size,
        };
        let to = self.on_screen(&overlay)?;
        x.create_window(
            32,
            window,
            self.root,
            to.0,
            to.1,
            size.0,
            size.1,
            0,
            WindowClass::INPUT_OUTPUT,
            self.visual,
            &CreateWindowAux::new()
                .border_pixel(0)
                .background_pixel(0)
                .colormap(self.colormap)
                .event_mask(
                    EventMask::BUTTON_PRESS | EventMask::ENTER_WINDOW | EventMask::LEAVE_WINDOW,
                ),
        )?;
        let set = |property: Atom, kind: AtomEnum, values: &[u32]| {
            x.change_property32(PropMode::REPLACE, window, property, kind, values)
        };
        set(
            AtomEnum::WM_TRANSIENT_FOR.into(),
            AtomEnum::WINDOW,
            &[studio],
        )?;
        set(
            atoms._NET_WM_STATE,
            AtomEnum::ATOM,
            &[
                atoms._NET_WM_STATE_SKIP_TASKBAR,
                atoms._NET_WM_STATE_SKIP_PAGER,
                atoms._KDE_NET_WM_STATE_SKIP_SWITCHER,
            ],
        )?;
        // No title bar, and no focus when it appears.
        x.change_property32(
            PropMode::REPLACE,
            window,
            atoms._MOTIF_WM_HINTS,
            atoms._MOTIF_WM_HINTS,
            &[2, 0, 0, 0, 0],
        )?;
        set(atoms._NET_WM_USER_TIME, AtomEnum::CARDINAL, &[0])?;
        WmHints {
            input: Some(false),
            ..Default::default()
        }
        .set(x, window)?;
        let fixed = (size.0.into(), size.1.into());
        WmSizeHints {
            position: Some((
                WmSizeHintsSpecification::UserSpecified,
                to.0.into(),
                to.1.into(),
            )),
            min_size: Some(fixed),
            max_size: Some(fixed),
            win_gravity: Some(Gravity::STATIC),
            ..Default::default()
        }
        .set_normal_hints(x, window)?;
        x.change_property8(
            PropMode::REPLACE,
            window,
            AtomEnum::WM_CLASS,
            AtomEnum::STRING,
            format!("{class}\0{class}\0").as_bytes(),
        )?;
        if !clickable {
            x.shape_rectangles(
                SO::SET,
                SK::INPUT,
                ClipOrdering::UNSORTED,
                window,
                0,
                0,
                &[],
            )?;
        }
        x.change_window_attributes(
            studio,
            &ChangeWindowAttributesAux::new().event_mask(EventMask::STRUCTURE_NOTIFY),
        )?;
        self.paint(&overlay, picture)?;
        x.map_window(window)?
            .check()
            .context("Studio could not be covered")?;
        Ok(overlay)
    }

    fn on_screen(&self, o: &Overlay) -> Result<(i16, i16)> {
        let at = self
            .x
            .translate_coordinates(o.studio, self.root, o.at.0, o.at.1)?
            .reply()?;
        Ok((at.dst_x, at.dst_y))
    }

    /// Puts the window back in its place after Studio's has moved.
    pub fn place(&self, o: &Overlay) -> Result<()> {
        let to = self.on_screen(o)?;
        let to = ConfigureWindowAux::new()
            .x(i32::from(to.0))
            .y(i32::from(to.1));
        self.x.configure_window(o.window, &to)?.ignore_error();
        self.x.flush()?;
        Ok(())
    }

    /// Shows premultiplied blue, green, red and alpha. The server keeps the
    /// picture as the window's background, so nothing has to be drawn again
    /// when the window was hidden.
    pub fn paint(&self, o: &Overlay, picture: &[u8]) -> Result<()> {
        let x = &self.x;
        let (pixmap, gc) = (x.generate_id()?, x.generate_id()?);
        let (w, h) = o.size;
        x.create_pixmap(32, pixmap, o.window, w, h)?;
        x.create_gc(gc, pixmap, &CreateGCAux::new())?;
        x.put_image(
            ImageFormat::Z_PIXMAP,
            pixmap,
            gc,
            w,
            h,
            0,
            0,
            0,
            32,
            picture,
        )?;
        x.change_window_attributes(
            o.window,
            &ChangeWindowAttributesAux::new().background_pixmap(pixmap),
        )?;
        x.clear_area(false, o.window, 0, 0, 0, 0)?;
        x.free_gc(gc)?;
        x.free_pixmap(pixmap)?;
        x.flush()?;
        Ok(())
    }

    /// It may be gone already if Studio has closed.
    pub fn remove(&self, o: &Overlay) -> Result<()> {
        self.x.destroy_window(o.window)?.ignore_error();
        self.x.flush()?;
        Ok(())
    }

    /// What happened, after waiting a moment if nothing did.
    pub fn events(&self, pause: Duration) -> Result<Vec<Event>> {
        let mut event = self.x.poll_for_event()?;
        if event.is_none() {
            let mut fd = libc::pollfd {
                fd: self.x.stream().as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            // SAFETY: one valid pollfd, for a connection that outlives the call.
            unsafe { libc::poll(&mut fd, 1, pause.as_millis() as i32) };
            event = self.x.poll_for_event()?;
        }
        let mut all = Vec::new();
        while let Some(e) = event {
            all.push(e);
            event = self.x.poll_for_event()?;
        }
        Ok(all)
    }
}
