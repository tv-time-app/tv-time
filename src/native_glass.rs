//! Native materials below the transparent Iced renderer. Keep all input and
//! typography in Iced and measure the actual layout, including locale and zoom.
use crate::Msg;
use iced::{
    Rectangle, Task,
    advanced::widget::{self, Id, Operation, operation::Outcome},
    window,
};
use objc2::{MainThreadOnly, msg_send, rc::Retained, runtime::AnyClass};
use objc2_app_kit::*;
use raw_window_handle::RawWindowHandle;
use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
};

static READY: AtomicBool = AtomicBool::new(false);
pub fn ready() -> bool {
    READY.load(Ordering::Relaxed)
}

#[derive(Default)]
struct Frames(Vec<Rectangle>);
impl Operation<Vec<Rectangle>> for Frames {
    fn traverse(&mut self, visit: &mut dyn FnMut(&mut dyn Operation<Vec<Rectangle>>)) {
        visit(self);
    }
    fn container(&mut self, id: Option<&Id>, rect: Rectangle) {
        if let Some(id) = id
            && [
                "tabs",
                "tools-glass",
                "mode-glass",
                "dates-glass",
                "watch-glass",
                "field-glass",
            ]
            .iter()
            .any(|name| id == &Id::new(name))
        {
            self.0.push(rect);
        }
    }
    fn finish(&self) -> Outcome<Vec<Rectangle>> {
        Outcome::Some(self.0.clone())
    }
}
struct Materials {
    base: Retained<NSView>,
    pills: Vec<Retained<NSView>>,
}
thread_local! { static MATERIALS: RefCell<Option<Materials>> = const { RefCell::new(None) }; }

pub fn sync(scale: f32, dark: bool) -> Task<Msg> {
    if cfg!(test) || AnyClass::get(c"NSGlassEffectView").is_none() {
        return Task::none();
    }
    widget::operate(Frames::default()).then(move |frames| {
        window::oldest().then(move |id| {
            let Some(id) = id else { return Task::none() };
            let frames = frames.clone();
            window::run(id, move |handle| {
                let Ok(raw) = handle.window_handle() else {
                    return;
                };
                let RawWindowHandle::AppKit(native) = raw.as_raw() else {
                    return;
                };
                // window::run holds this view alive on the AppKit thread.
                let view = unsafe { native.ns_view.cast::<NSView>().as_ref() };
                install(view, scale.into(), dark, &frames);
            })
            .map(|_| Msg::Redraw)
        })
    })
}
fn install(view: &NSView, scale: f64, dark: bool, frames: &[Rectangle]) {
    let Some(class) = AnyClass::get(c"NSGlassEffectView") else {
        return;
    };
    let Some(parent) = (unsafe { view.superview() }) else {
        return;
    };
    if frames.is_empty() {
        return;
    }
    MATERIALS.with_borrow_mut(|slot| {
        let m = slot.get_or_insert_with(|| {
            let base = NSView::initWithFrame(NSView::alloc(view.mtm()), view.frame());
            parent.addSubview_positioned_relativeTo(&base, NSWindowOrderingMode::Below, Some(view));
            Materials {
                base,
                pills: vec![],
            }
        });
        m.base.setFrame(view.frame());
        if let Some(window) = view.window() {
            let tone = if dark { 16.0 } else { 248.0 } / 255.;
            window.setBackgroundColor(Some(&NSColor::colorWithSRGBRed_green_blue_alpha(
                tone, tone, tone, 1.0,
            )));
        }
        // Both names are exported AppKit constants.
        let appearance = NSAppearance::appearanceNamed(unsafe {
            if dark {
                NSAppearanceNameDarkAqua
            } else {
                NSAppearanceNameAqua
            }
        });
        m.base.setAppearance(appearance.as_deref());
        for (i, r) in frames.iter().enumerate() {
            let mut rect = view.bounds();
            rect.origin.x = f64::from(r.x) * scale;
            rect.origin.y = f64::from(r.y) * scale;
            rect.size.width = f64::from(r.width) * scale;
            rect.size.height = f64::from(r.height) * scale;
            if !view.isFlipped() {
                rect.origin.y = view.bounds().size.height - rect.origin.y - rect.size.height
            }
            let frame = m.base.convertRect_fromView(rect, Some(view));
            if i == m.pills.len() {
                // Resolve at runtime so older macOS versions can load this binary.
                let pill: Retained<NSView> = unsafe { msg_send![class, new] };
                m.base.addSubview(&pill);
                m.pills.push(pill);
            }
            let pill = &m.pills[i];
            pill.setFrame(frame);
            // NSGlassEffectView.cornerRadius is CGFloat on 64-bit macOS.
            unsafe {
                let _: () = msg_send![pill,setCornerRadius:frame.size.height*0.5];
            }
            pill.setHidden(false);
        }
        for pill in &m.pills[frames.len()..] {
            pill.setHidden(true)
        }
        READY.store(true, Ordering::Relaxed);
    });
}
