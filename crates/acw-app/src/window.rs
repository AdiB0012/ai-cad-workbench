//! The app's window: it opens where the user left it (spec section 7,
//! "Layout"), and none of the browser's own keys does anything in it.
//!
//! The settings file keeps the place, so it belongs to this computer and
//! to no project. The window tells of each move while the user drags it,
//! so its place is read once it stands still ([`keep_settled`]) and once
//! more when the user closes it ([`keep_last`]).

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::utils::config::PreventOverflowConfig;
use tauri::{
    App, AppHandle, LogicalSize, Manager, Monitor, PhysicalPosition, Runtime, WebviewWindow,
    WebviewWindowBuilder, WindowEvent,
};

use crate::commands::Bench;
use crate::workbench::Failure;

/// How long the window has to stand still before its place is read. On a
/// click on Maximize the new corner comes before the word that the window
/// is maximized, so a place read at once could mix the two.
const SETTLED: Duration = Duration::from_millis(500);

/// How much of the title bar has to be on a screen, in CSS pixels: enough
/// to see the window and to drag it back.
const TITLE_WIDTH: f64 = 120.0;
const TITLE_HEIGHT: f64 = 32.0;

/// How far the corner may lie above its screen, in CSS pixels, since
/// systems count an invisible border to the window.
const BORDER: f64 = 10.0;

/// Where the window was last, as the settings file keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WindowPlace {
    /// The window's upper left corner in the desktop's own pixels, which
    /// run over all screens. On a screen to the left of the main one, `x`
    /// is below zero.
    pub x: i32,
    pub y: i32,
    /// The size of what the window shows, in CSS pixels, so it holds as
    /// much after a change of the screen's scale.
    pub width: u32,
    pub height: u32,
    /// Whether the window fills its screen. The other values then say where
    /// it goes when the user makes it smaller again.
    pub maximized: bool,
}

/// The part of a screen that windows may take, in the desktop's pixels.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Screen {
    left: f64,
    top: f64,
    right: f64,
    bottom: f64,
    /// The screen's pixels to a CSS pixel.
    scale: f64,
}

impl From<&Monitor> for Screen {
    fn from(monitor: &Monitor) -> Self {
        let area = monitor.work_area();
        let (left, top) = (f64::from(area.position.x), f64::from(area.position.y));
        Self {
            left,
            top,
            right: left + f64::from(area.size.width),
            bottom: top + f64::from(area.size.height),
            scale: monitor.scale_factor(),
        }
    }
}

impl Screen {
    /// How much of the width of a window at `place` is on this screen, in
    /// the desktop's pixels.
    fn shows(&self, place: &WindowPlace) -> f64 {
        let left = f64::from(place.x);
        let right = left + f64::from(place.width) * self.scale;
        right.min(self.right) - left.max(self.left)
    }

    /// Whether the user can see and reach the title bar of a window at
    /// `place` on this screen.
    fn holds(&self, place: &WindowPlace) -> bool {
        let y = f64::from(place.y);
        self.shows(place) >= TITLE_WIDTH * self.scale
            && y >= self.top - BORDER * self.scale
            && y + TITLE_HEIGHT * self.scale <= self.bottom
    }

    /// `place` on this screen: as it is if the screen holds it, else in the
    /// middle, no larger than the screen.
    fn take(&self, place: WindowPlace) -> WindowPlace {
        if self.holds(&place) {
            return place;
        }
        let middle = |from: f64, to: f64, size: u32| {
            let size = f64::from(size).min((to - from) / self.scale).floor();
            // The casts saturate, and a screen's pixels fit.
            #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
            let found = (
                ((from + to - size * self.scale) / 2.0).round() as i32,
                size as u32,
            );
            found
        };
        let (x, width) = middle(self.left, self.right, place.width);
        let (y, height) = middle(self.top, self.bottom, place.height);
        WindowPlace {
            x,
            y,
            width,
            height,
            ..place
        }
    }
}

/// The screen on which a window at `place` opens as it was, if there still
/// is one: it holds the title bar, and the window is no larger than all
/// screens together, or than its smallest size (`least`), which a small
/// screen may not hold either. Of two screens it is the one that shows more
/// of it, as for the system.
fn screen_of(place: &WindowPlace, screens: &[Screen], least: LogicalSize<f64>) -> Option<Screen> {
    let over = |from: fn(&Screen) -> f64, to: fn(&Screen) -> f64| {
        let start = screens.iter().map(from).fold(f64::INFINITY, f64::min);
        let end = screens.iter().map(to).fold(f64::NEG_INFINITY, f64::max);
        end - start
    };
    let screen = screens
        .iter()
        .filter(|screen| screen.holds(place))
        .max_by(|a, b| a.shows(place).total_cmp(&b.shows(place)))?;
    let (width, height) = (f64::from(place.width), f64::from(place.height));
    let fits = width * screen.scale
        <= over(|s| s.left, |s| s.right).max(least.width * screen.scale)
        && height * screen.scale <= over(|s| s.top, |s| s.bottom).max(least.height * screen.scale);
    fits.then_some(*screen)
}

/// Opens the window that `tauri.conf.json` describes, where `kept` says it
/// was. If no screen holds that place any more, such as one that was
/// unplugged, it opens in the middle of the main screen. The configuration
/// leaves the window to this function (`create`), as only a running app
/// knows the screens. An app without a window in its configuration, such as
/// a test's, opens none.
///
/// # Errors
/// If the system gives the app no window.
pub fn open<R: Runtime>(app: &App<R>, kept: Option<WindowPlace>) -> tauri::Result<()> {
    let Some(mut config) = app.config().app.windows.first().cloned() else {
        return Ok(());
    };
    // Only who works on the app reloads its page, or looks into it.
    config.browser_accelerator_keys |= cfg!(debug_assertions);
    let screens: Vec<Screen> = app.available_monitors()?.iter().map(Screen::from).collect();
    let least = LogicalSize::new(
        config.min_width.unwrap_or_default(),
        config.min_height.unwrap_or_default(),
    );
    let screen = kept.and_then(|place| screen_of(&place, &screens, least));
    if let Some(place) = kept {
        config.width = f64::from(place.width);
        config.height = f64::from(place.height);
        // It shows once it is in its place, so it does not jump there.
        config.visible = false;
        if let Some(screen) = screen {
            // On its own screen from the start, whose scale it then has.
            config.center = false;
            config.x = Some(f64::from(place.x) / screen.scale);
            config.y = Some(f64::from(place.y) / screen.scale);
        } else {
            config.center = true;
            config.prevent_overflow = Some(PreventOverflowConfig::Enable(true));
        }
    }
    let window = WebviewWindowBuilder::from_config(app, &config)?.build()?;
    if let (Some(place), Some(_)) = (kept, screen) {
        // The corner to the pixel: the one above went through a scale.
        window.set_position(PhysicalPosition::new(place.x, place.y))?;
        window.set_size(LogicalSize::new(place.width, place.height))?;
    }
    // A smoke run is a check of the installer: it leaves no trace.
    if let Some(keeper) = app.try_state::<Keeper>() {
        // Where the window goes when a maximized one is made smaller.
        let small = match kept.filter(|_| screen.is_some()) {
            Some(place) => Some(place),
            None => read(&window, None)?,
        };
        keeper.lock().place = small;
        watch(&window);
    }
    if let Some(place) = kept {
        if place.maximized {
            window.maximize()?;
        }
        window.show()?;
    }
    Ok(())
}

/// What the app knows of where its window is. Its lock is never held while
/// the window is asked: the window answers on the main thread, which takes
/// the lock too.
#[derive(Debug, Default)]
pub struct Keeper(Mutex<Kept>);

#[derive(Debug, Default)]
struct Kept {
    /// Where the window was when it last stood still.
    place: Option<WindowPlace>,
    /// When it last moved or changed its size, until its place is read.
    moved: Option<Instant>,
    /// The user closed it, so what it says from here on counts no more.
    closed: bool,
}

impl Keeper {
    fn lock(&self) -> std::sync::MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Whether the window moved and has stood still since. Says so once
    /// for each time.
    fn settled(&self, now: Instant) -> bool {
        let mut kept = self.lock();
        let settled = !kept.closed
            && kept
                .moved
                .is_some_and(|at| now.saturating_duration_since(at) >= SETTLED);
        if settled {
            kept.moved = None;
        }
        settled
    }

    /// Reads where `window` is.
    fn look<R: Runtime>(&self, window: &WebviewWindow<R>) -> tauri::Result<()> {
        let last = self.lock().place;
        let place = read(window, last)?;
        self.lock().place = place;
        Ok(())
    }
}

/// Follows the window's moves until the user closes it.
fn watch<R: Runtime>(window: &WebviewWindow<R>) {
    let watched = window.clone();
    window.on_window_event(move |event| {
        let Some(keeper) = watched.try_state::<Keeper>() else {
            return;
        };
        match event {
            WindowEvent::Moved(_) | WindowEvent::Resized(_) => {
                keeper.lock().moved = Some(Instant::now());
            }
            WindowEvent::CloseRequested { .. } => {
                if let Err(err) = keeper.look(&watched) {
                    crate::report!("the window does not say where it is: {err}");
                }
                keeper.lock().closed = true;
            }
            _ => {}
        }
    });
}

/// Where `window` is, after it was at `last`. A minimized window is where
/// it was before. A maximized one keeps the place it goes back to, taken
/// along if the user moved it to another screen meanwhile.
fn read<R: Runtime>(
    window: &WebviewWindow<R>,
    last: Option<WindowPlace>,
) -> tauri::Result<Option<WindowPlace>> {
    if window.is_minimized()? {
        return Ok(last);
    }
    if window.is_maximized()? {
        let screen = window.current_monitor()?.as_ref().map(Screen::from);
        return Ok(last.map(|place| WindowPlace {
            maximized: true,
            ..screen.map_or(place, |screen| screen.take(place))
        }));
    }
    let corner = window.outer_position()?;
    let size: LogicalSize<u32> = window.inner_size()?.to_logical(window.scale_factor()?);
    Ok(Some(WindowPlace {
        x: corner.x,
        y: corner.y,
        width: size.width,
        height: size.height,
        maximized: false,
    }))
}

/// Keeps the window's place in the settings file once it stands still after
/// a move, so it is there after a crash too. Not for the main thread, which
/// has to answer where the window is.
///
/// # Errors
/// If the window does not say where it is.
pub fn keep_settled<R: Runtime>(
    app: &AppHandle<R>,
    bench: &Bench,
    now: Instant,
) -> Result<(), Failure> {
    let Some(keeper) = app.try_state::<Keeper>() else {
        return Ok(());
    };
    if !keeper.settled(now) {
        return Ok(());
    }
    for window in app.webview_windows().values() {
        keeper
            .look(window)
            .map_err(|err| Failure::new("window", err.to_string()))?;
    }
    keep_last(app, bench)
}

/// Keeps the place the window had when it was last read.
///
/// # Errors
/// If the command queue refuses the change, which it does not.
pub fn keep_last<R: Runtime>(app: &AppHandle<R>, bench: &Bench) -> Result<(), Failure> {
    let place = app.try_state::<Keeper>().and_then(|k| k.lock().place);
    match place {
        Some(place) if bench.read(|wb| wb.window_place()) != Some(place) => bench
            .change(app, |wb, _| {
                wb.set_window_place(place);
                Ok(())
            })
            .map(|_| ()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A screen of 1920 x 1080 at its own scale, with a task bar below.
    const MAIN: Screen = Screen {
        left: 0.0,
        top: 0.0,
        right: 1920.0,
        bottom: 1032.0,
        scale: 1.0,
    };
    /// A 4K screen at 150 % to the left of it.
    const LEFT: Screen = Screen {
        left: -3840.0,
        top: -300.0,
        right: 0.0,
        bottom: 1788.0,
        scale: 1.5,
    };

    /// The smallest size of the window (`tauri.conf.json`).
    const LEAST: LogicalSize<f64> = LogicalSize {
        width: 1024.0,
        height: 640.0,
    };

    fn at(x: i32, y: i32, width: u32, height: u32) -> WindowPlace {
        WindowPlace {
            x,
            y,
            width,
            height,
            maximized: false,
        }
    }

    #[test]
    fn a_place_counts_while_a_screen_shows_the_title_bar() {
        for (place, screen) in [
            (at(240, 60, 1440, 900), Some(MAIN)),
            // Snapped to the left half: the invisible border sticks out.
            (at(-7, 0, 960, 1000), Some(MAIN)),
            // Partly out at a side or below, as the user left it.
            (at(1700, 60, 1440, 900), Some(MAIN)),
            (at(-1300, 990, 1440, 900), Some(MAIN)),
            // Its bar is out of reach.
            (at(1850, 60, 1440, 900), None),
            (at(240, 1020, 1440, 900), None),
            (at(240, -200, 1440, 900), None),
            // On the screen that is gone.
            (at(-3000, 100, 1440, 900), None),
            // Larger than all there is, as on a screen of more pixels.
            (at(50, 50, 2400, 900), None),
            (at(50, 50, 1440, 1300), None),
            (at(0, 0, u32::MAX, u32::MAX), None),
            (at(i32::MIN, i32::MAX, 1440, 900), None),
        ] {
            assert_eq!(screen_of(&place, &[MAIN], LEAST), screen, "{place:?}");
        }
    }

    #[test]
    fn a_place_belongs_to_the_screen_it_is_on() {
        let both = [MAIN, LEFT];
        assert_eq!(
            screen_of(&at(-3000, 100, 1440, 900), &both, LEAST),
            Some(LEFT)
        );
        assert_eq!(screen_of(&at(240, 60, 1440, 900), &both, LEAST), Some(MAIN));
        // Over both screens, and larger than one of them.
        assert_eq!(
            screen_of(&at(-1500, 60, 2200, 900), &both, LEAST),
            Some(LEFT)
        );
        // A computer that names no screen.
        assert_eq!(screen_of(&at(240, 60, 1440, 900), &[], LEAST), None);
    }

    /// A laptop's screen of 1366 x 768 at 125 % is lower than the smallest
    /// window. That is no reason to move the window at each start.
    #[test]
    fn a_window_that_cannot_get_smaller_stays_on_a_small_screen() {
        let small = Screen {
            left: 0.0,
            top: 0.0,
            right: 1366.0,
            bottom: 720.0,
            scale: 1.25,
        };
        for (place, screen) in [
            (at(30, 12, 1024, 640), Some(small)),
            (at(30, 12, 1024, 641), None),
            (at(30, 12, 1100, 640), None),
        ] {
            assert_eq!(screen_of(&place, &[small], LEAST), screen, "{place:?}");
        }
    }

    /// The user maximized the window on another screen than the one it goes
    /// back to: it is kept for the screen it fills.
    #[test]
    fn a_screen_takes_a_place_along_into_its_middle() {
        assert_eq!(MAIN.take(at(240, 60, 1440, 900)), at(240, 60, 1440, 900));
        // 1440 x 900 CSS pixels are 2160 x 1350 pixels of the 4K screen.
        let taken = LEFT.take(at(240, 60, 1440, 900));
        assert_eq!(taken, at(-3000, 69, 1440, 900));
        assert!(LEFT.holds(&taken));
        // One that is larger than the screen gets smaller.
        let taken = MAIN.take(at(-3000, 100, 2400, 1300));
        assert_eq!(taken, at(0, 0, 1920, 1032));
        assert_eq!(screen_of(&taken, &[MAIN], LEAST), Some(MAIN));
    }

    #[test]
    fn the_place_is_read_once_the_window_stands_still() {
        let keeper = Keeper::default();
        let start = Instant::now();
        let after = |ms| start + Duration::from_millis(ms);
        assert!(!keeper.settled(after(5_000)), "it never moved");
        keeper.lock().moved = Some(start);
        assert!(!keeper.settled(after(499)));
        keeper.lock().moved = Some(after(400));
        assert!(!keeper.settled(after(899)), "it still moved");
        assert!(keeper.settled(after(900)));
        assert!(!keeper.settled(after(2_000)), "it was read");
        // A window that closes says nothing more of use.
        keeper.lock().moved = Some(start);
        keeper.lock().closed = true;
        assert!(!keeper.settled(after(2_000)));
    }
}
