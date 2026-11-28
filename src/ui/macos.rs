//! macOS window chrome that winit doesn't expose:
//! - the system blur (an `NSVisualEffectView`) behind the transparent egui
//!   surface, like the Electron build's `vibrancy: 'under-window'`;
//! - traffic lights moved to sit centred in the 56 px toolbar;
//! - native window dragging from the toolbar background (started on the
//!   mouse-down, which is what `performWindowDragWithEvent:` needs), with
//!   the system's double-click action (zoom / minimise).

use objc2::rc::Retained;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAppearance, NSAppearanceCustomization, NSAppearanceNameAqua, NSAppearanceNameDarkAqua, NSApplication,
    NSAutoresizingMaskOptions, NSColor, NSEventType, NSView, NSVisualEffectBlendingMode, NSVisualEffectMaterial,
    NSVisualEffectState, NSVisualEffectView, NSWindow, NSWindowButton, NSWindowOrderingMode, NSWindowStyleMask,
    NSWindowTitleVisibility,
};
use objc2_foundation::{NSPoint, NSString, NSUserDefaults};
use raw_window_handle::{HasWindowHandle, RawWindowHandle};

/// Where the close button's top-left sits, from the window's top-left.
const TRAFFIC_LIGHT_X: f64 = 22.0;

pub struct Chrome {
    window: Retained<NSWindow>,
    mtm: MainThreadMarker,
    pub blurred: bool,
}

impl Chrome {
    /// Hook into the app's main window. `None` if the handle isn't AppKit.
    pub fn attach(handle: &impl HasWindowHandle, blur: bool) -> Option<Self> {
        let mtm = MainThreadMarker::new()?;
        let RawWindowHandle::AppKit(h) = handle.window_handle().ok()?.as_raw() else { return None };
        // SAFETY: winit hands out the NSView backing this live window; we're
        // on the main thread (checked above) and only borrow it here.
        let view: &NSView = unsafe { h.ns_view.cast::<NSView>().as_ref() };
        let window = view.window()?;
        let blurred = blur && install_blur(&window, mtm);
        Some(Self { window, mtm, blurred })
    }

    /// Keep the traffic lights centred in a toolbar `toolbar_h` tall. AppKit
    /// re-lays the title bar out on resize and focus changes, so this runs
    /// every frame and only touches views that drifted.
    pub fn place_traffic_lights(&self, toolbar_h: f64) {
        if self.window.styleMask().contains(NSWindowStyleMask::FullScreen) {
            return;
        }
        let buttons: Vec<_> = [NSWindowButton::CloseButton, NSWindowButton::MiniaturizeButton, NSWindowButton::ZoomButton]
            .into_iter()
            .filter_map(|b| self.window.standardWindowButton(b))
            .collect();
        let [close, mini, _] = buttons.as_slice() else { return };
        // SAFETY: the buttons sit in AppKit's title bar view hierarchy, which
        // exists for as long as the window has a title bar; we only read and
        // resize these views on the main thread.
        let container = unsafe { close.superview().and_then(|v| v.superview()) };
        let Some(container) = container else { return };
        let Some(content) = self.window.contentView() else { return };
        // Make room for the whole toolbar rather than extending the title
        // bar by an estimated inset. The button's own superview can have a
        // different origin on different macOS releases.
        let mut bar = container.frame();
        let window_h = self.window.frame().size.height;
        if (bar.size.height - toolbar_h).abs() > 0.5 || (bar.origin.y - (window_h - toolbar_h)).abs() > 0.5 {
            bar.size.height = toolbar_h;
            bar.origin.y = window_h - toolbar_h;
            container.setFrame(bar);
        }
        let spacing = (mini.frame().origin.x - close.frame().origin.x).abs().max(20.0);
        let bounds = content.bounds();
        let top = if content.isFlipped() { bounds.origin.y } else { bounds.origin.y + bounds.size.height };
        let center_y = if content.isFlipped() { top + toolbar_h / 2.0 } else { top - toolbar_h / 2.0 };
        for (i, button) in buttons.iter().enumerate() {
            // SAFETY: these views belong to this live NSWindow and all
            // frame reads and writes happen on the main thread.
            let Some(parent) = (unsafe { button.superview() }) else { continue };
            let size = button.frame().size;
            let target_center = NSPoint::new(bounds.origin.x + TRAFFIC_LIGHT_X + size.width / 2.0 + spacing * i as f64, center_y);
            let point = parent.convertPoint_fromView(target_center, Some(&content));
            let target = NSPoint::new((point.x - size.width / 2.0).round(), (point.y - size.height / 2.0).round());
            let current = button.frame().origin;
            if (current.x - target.x).abs() > 0.5 || (current.y - target.y).abs() > 0.5 {
                button.setFrameOrigin(target);
            }
        }
    }

    /// Call when the toolbar background is pressed: drag the window, or run
    /// the user's double-click title bar action.
    pub fn title_bar_pressed(&self) {
        let app = NSApplication::sharedApplication(self.mtm);
        let Some(event) = app.currentEvent() else { return };
        if event.r#type() != NSEventType::LeftMouseDown {
            return;
        }
        if event.clickCount() >= 2 {
            let action = NSUserDefaults::standardUserDefaults()
                .stringForKey(&NSString::from_str("AppleActionOnDoubleClick"))
                .map(|s| s.to_string())
                .unwrap_or_else(|| "Maximize".into());
            match action.as_str() {
                "Minimize" => self.window.miniaturize(None),
                "None" => {}
                _ => self.window.zoom(None),
            }
        } else {
            self.window.performWindowDragWithEvent(&event);
        }
    }
}

/// Put a behind-window blur under the window's content view. It must be a
/// sibling *below* the content view: as a subview it would cover the GL
/// surface.
fn install_blur(window: &NSWindow, mtm: MainThreadMarker) -> bool {
    let Some(content) = window.contentView() else { return false };
    // SAFETY: the content view's superview is the window's frame view, owned
    // by the window; we add a subview to it on the main thread.
    let Some(frame_view) = (unsafe { content.superview() }) else { return false };
    let effect = NSVisualEffectView::initWithFrame(NSVisualEffectView::alloc(mtm), frame_view.bounds());
    effect.setMaterial(NSVisualEffectMaterial::UnderWindowBackground);
    effect.setBlendingMode(NSVisualEffectBlendingMode::BehindWindow);
    effect.setState(NSVisualEffectState::Active);
    effect.setAutoresizingMask(NSAutoresizingMaskOptions::ViewWidthSizable | NSAutoresizingMaskOptions::ViewHeightSizable);
    frame_view.addSubview_positioned_relativeTo(&effect, NSWindowOrderingMode::Below, Some(&content));
    true
}

/// Keep the settings title bar in the same appearance as its egui content.
/// It is an independent opaque window, even when the main window is translucent.
pub fn style_settings_window(dark: bool) {
    let Some(mtm) = MainThreadMarker::new() else { return };
    let app = NSApplication::sharedApplication(mtm);
    for window in app.windows() {
        if window.title().to_string() != "Airfetch Settings" {
            continue;
        }
        // SAFETY: AppKit's appearance constants are immutable globals.
        let name = unsafe { if dark { NSAppearanceNameDarkAqua } else { NSAppearanceNameAqua } };
        let appearance = NSAppearance::appearanceNamed(name);
        window.setAppearance(appearance.as_deref());
        window.setTitleVisibility(NSWindowTitleVisibility::Visible);
        window.setTitlebarAppearsTransparent(false);
        let color = if dark { (0x1c as f64 / 255.0, 0x1c as f64 / 255.0, 0x20 as f64 / 255.0) } else { (0.93, 0.93, 0.94) };
        window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(color.0, color.1, color.2, 1.0)));
        window.setOpaque(true);
    }
}
