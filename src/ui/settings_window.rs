use crate::settings::{
    format_hm, parse_hm, DayOfWeek, ReminderStyle, Settings, SoundType, TrayDisplayMode,
};
use crate::system::dispatch_to_main;
use crate::ui::{
    attach_control_action, hex_from_ns_color, make_bold_label, make_button, make_card_box,
    make_label, make_secondary_label, ns_color_from_hex, ActionHandler, FlippedView,
    TextChangeDelegate,
};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSAlert, NSAlertStyle, NSApplication, NSBackingStoreType, NSBezelStyle, NSBorderType, NSBox,
    NSButton, NSColor, NSColorWell, NSControlStateValueOff, NSControlStateValueOn, NSFont,
    NSPopUpButton, NSScrollView, NSSlider, NSSwitch, NSTabView, NSTabViewItem, NSTextAlignment,
    NSTextField, NSTextFieldDelegate, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::cell::RefCell;
use std::ffi::c_void;
use std::rc::Rc;

#[derive(Clone, Debug)]
pub enum SettingsUiEvent {
    SaveSettings(Settings),
    PreviewSound { sound: SoundType, volume: f32 },
    WelcomeDismissed,
}

struct TabContainers {
    general_scroll: Retained<NSScrollView>,
    general_doc: Retained<FlippedView>,
    hours_scroll: Retained<NSScrollView>,
    hours_doc: Retained<FlippedView>,
    system_scroll: Retained<NSScrollView>,
    system_doc: Retained<FlippedView>,
}

struct LiveInputs {
    daily_goal_field: Option<Retained<NSTextField>>,
    cup_size_field: Option<Retained<NSTextField>>,
    interval_field: Option<Retained<NSTextField>>,
    snooze_field: Option<Retained<NSTextField>>,
    idle_field: Option<Retained<NSTextField>>,
    title_field: Option<Retained<NSTextField>>,
    message_field: Option<Retained<NSTextField>>,
    range_fields: Vec<(DayOfWeek, Retained<NSTextField>, Retained<NSTextField>)>,
    volume_label: Option<Retained<NSTextField>>,
    preview_button: Option<Retained<NSButton>>,
    theme_card: Option<Retained<NSBox>>,
    theme_labels: Vec<Retained<NSTextField>>,
    accent_hex_label: Option<Retained<NSTextField>>,
    text_hex_label: Option<Retained<NSTextField>>,
    accent_well: Option<Retained<NSColorWell>>,
    text_well: Option<Retained<NSColorWell>>,
}

impl LiveInputs {
    fn empty() -> Self {
        Self {
            daily_goal_field: None,
            cup_size_field: None,
            interval_field: None,
            snooze_field: None,
            idle_field: None,
            title_field: None,
            message_field: None,
            range_fields: Vec::new(),
            volume_label: None,
            preview_button: None,
            theme_card: None,
            theme_labels: Vec::new(),
            accent_hex_label: None,
            text_hex_label: None,
            accent_well: None,
            text_well: None,
        }
    }
}

struct SettingsUiState {
    mtm: MainThreadMarker,
    wake_fn: extern "C" fn(*mut c_void),
    window: Retained<NSWindow>,
    saved: Settings,
    draft: Settings,
    has_invalid_inputs: bool,
    chrome_handlers: Vec<Retained<ActionHandler>>,
    tab_handlers: Vec<Retained<ActionHandler>>,
    text_delegate: Option<Retained<TextChangeDelegate>>,
    tabs: Option<TabContainers>,
    inputs: LiveInputs,
    save_button: Option<Retained<NSButton>>,
    saved_label: Option<Retained<NSTextField>>,
    pending_events: Vec<SettingsUiEvent>,
}

pub struct SettingsWindowController {
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    state: Rc<RefCell<SettingsUiState>>,
}

impl SettingsWindowController {
    pub fn new(
        mtm: MainThreadMarker,
        initial_settings: Settings,
        wake_fn: extern "C" fn(*mut c_void),
    ) -> Self {
        let win_width = 620.0;
        let win_height = 660.0;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(win_width, win_height)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        window.setTitle(&NSString::from_str("WaterReminder — Ayarlar"));
        window.setMinSize(NSSize::new(win_width, win_height));
        window.setMaxSize(NSSize::new(win_width, win_height));
        unsafe {
            window.setReleasedWhenClosed(false);
        }
        window.center();

        let state = Rc::new(RefCell::new(SettingsUiState {
            mtm,
            wake_fn,
            window: window.clone(),
            saved: initial_settings.clone(),
            draft: initial_settings,
            has_invalid_inputs: false,
            chrome_handlers: Vec::new(),
            tab_handlers: Vec::new(),
            text_delegate: None,
            tabs: None,
            inputs: LiveInputs::empty(),
            save_button: None,
            saved_label: None,
            pending_events: Vec::new(),
        }));

        Self::build_chrome(mtm, &window, &state);
        rebuild_all_tabs(&state);

        Self { mtm, window, state }
    }

    fn build_chrome(
        mtm: MainThreadMarker,
        window: &NSWindow,
        state: &Rc<RefCell<SettingsUiState>>,
    ) {
        let win_width = 620.0;
        let win_height = 660.0;

        let root = FlippedView::new(
            mtm,
            NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(win_width, win_height)),
        );

        let header_title = make_bold_label(
            mtm,
            NSRect::new(NSPoint::new(20.0, 14.0), NSSize::new(260.0, 24.0)),
            "WaterReminder Ayarları",
            16.0,
        );
        root.addSubview(&header_title);

        let saved_label = make_secondary_label(
            mtm,
            NSRect::new(NSPoint::new(win_width - 270.0, 17.0), NSSize::new(150.0, 20.0)),
            "Ayarlar kaydedildi",
            12.0,
        );
        saved_label.setAlignment(NSTextAlignment::Right);
        saved_label.setHidden(true);
        root.addSubview(&saved_label);

        let weak_save = Rc::downgrade(state);
        let save_btn = {
            let mut st = state.borrow_mut();
            let btn = make_button(
                mtm,
                NSRect::new(NSPoint::new(win_width - 108.0, 11.0), NSSize::new(88.0, 30.0)),
                "Kaydet",
                &mut st.chrome_handlers,
                move || {
                    if let Some(rc) = weak_save.upgrade() {
                        handle_save_clicked(&rc);
                    }
                },
            );
            btn.setEnabled(false);
            btn
        };
        root.addSubview(&save_btn);

        let weak_text = Rc::downgrade(state);
        let text_delegate = TextChangeDelegate::new(mtm, move || {
            if let Some(rc) = weak_text.upgrade() {
                sync_text_inputs_to_draft(&rc);
                update_dirty_state(&rc);
            }
        });

        let tab_view = NSTabView::initWithFrame(
            NSTabView::alloc(mtm),
            NSRect::new(
                NSPoint::new(14.0, 50.0),
                NSSize::new(win_width - 28.0, win_height - 62.0),
            ),
        );

        let tab_w = win_width - 56.0;
        let tab_h = win_height - 110.0;

        let (general_scroll, general_doc) = make_scroll_tab(mtm, tab_w, tab_h);
        let (hours_scroll, hours_doc) = make_scroll_tab(mtm, tab_w, tab_h);
        let (system_scroll, system_doc) = make_scroll_tab(mtm, tab_w, tab_h);

        for (title, view) in [
            ("Su & Hatırlatma", &general_scroll),
            ("Çalışma Saatleri", &hours_scroll),
            ("Görünüm & Sistem", &system_scroll),
        ] {
            let item = NSTabViewItem::new();
            item.setLabel(&NSString::from_str(title));
            item.setView(Some(view));
            tab_view.addTabViewItem(&item);
        }

        root.addSubview(&tab_view);
        window.setContentView(Some(&root));

        let mut st = state.borrow_mut();
        st.text_delegate = Some(text_delegate);
        st.tabs = Some(TabContainers {
            general_scroll,
            general_doc,
            hours_scroll,
            hours_doc,
            system_scroll,
            system_doc,
        });
        st.save_button = Some(save_btn);
        st.saved_label = Some(saved_label);
    }

    pub fn show(&self, current_settings: &Settings) {
        {
            let mut st = self.state.borrow_mut();
            st.saved = current_settings.clone();
            st.draft = current_settings.clone();
            st.has_invalid_inputs = false;
            if let Some(lbl) = &st.saved_label {
                lbl.setHidden(true);
            }
        }
        rebuild_all_tabs(&self.state);
        update_dirty_state(&self.state);

        let app = NSApplication::sharedApplication(self.mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
        self.window.center();
        self.window.makeKeyAndOrderFront(None);
    }

    pub fn sync_saved_settings(&self, current_settings: &Settings) {
        {
            let mut st = self.state.borrow_mut();
            if st.saved == st.draft {
                st.saved = current_settings.clone();
                st.draft = current_settings.clone();
            } else {
                st.saved = current_settings.clone();
            }
        }
        if self.window.isVisible() {
            rebuild_all_tabs(&self.state);
            update_dirty_state(&self.state);
        }
    }

    pub fn show_welcome_dialog(&self) {
        let alert = NSAlert::new(self.mtm);
        alert.setAlertStyle(NSAlertStyle::Informational);
        alert.setMessageText(&NSString::from_str("WaterReminder arka planda çalışır"));
        alert.setInformativeText(&NSString::from_str(
            "Menü çubuğundaki su damlası simgesinden hızlıca su ekleyebilir ve ayarları yönetebilirsin.",
        ));
        alert.addButtonWithTitle(&NSString::from_str("Anladım, başlayalım!"));
        alert.runModal();
        let wake_fn = {
            let mut st = self.state.borrow_mut();
            st.pending_events.push(SettingsUiEvent::WelcomeDismissed);
            st.wake_fn
        };
        dispatch_to_main(wake_fn);
    }

    pub fn take_events(&self) -> Vec<SettingsUiEvent> {
        let mut st = self.state.borrow_mut();
        std::mem::take(&mut st.pending_events)
    }
}

fn make_scroll_tab(
    mtm: MainThreadMarker,
    width: f64,
    height: f64,
) -> (Retained<NSScrollView>, Retained<FlippedView>) {
    let scroll = NSScrollView::initWithFrame(
        NSScrollView::alloc(mtm),
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height)),
    );
    scroll.setHasVerticalScroller(true);
    scroll.setDrawsBackground(false);
    scroll.setBorderType(NSBorderType::NoBorder);

    let doc = FlippedView::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width - 18.0, height)),
    );
    scroll.setDocumentView(Some(&doc));
    (scroll, doc)
}

fn clear_subviews(view: &NSView) {
    let subviews = view.subviews();
    let count = subviews.count();
    for i in (0..count).rev() {
        subviews.objectAtIndex(i).removeFromSuperview();
    }
}

fn parse_positive_u32(text: &str, min: u32, max: u32) -> Option<u32> {
    let val: u32 = text.trim().parse().ok()?;
    if val >= min && val <= max {
        Some(val)
    } else {
        None
    }
}

fn sync_text_inputs_to_draft(state: &Rc<RefCell<SettingsUiState>>) {
    let mut st = state.borrow_mut();
    let mut invalid = false;

    if let Some(f) = &st.inputs.title_field {
        st.draft.reminder_title = f.stringValue().to_string();
    }
    if let Some(f) = &st.inputs.message_field {
        st.draft.reminder_message = f.stringValue().to_string();
    }

    let num_fields: Vec<(Option<Retained<NSTextField>>, u32, u32, fn(&mut Settings, u32))> = vec![
        (st.inputs.daily_goal_field.clone(), 100, 10_000, |s, v| {
            s.daily_goal_ml = v
        }),
        (st.inputs.cup_size_field.clone(), 50, 2_000, |s, v| {
            s.cup_size_ml = v
        }),
        (st.inputs.interval_field.clone(), 1, 720, |s, v| {
            s.reminder_interval_minutes = v
        }),
        (st.inputs.snooze_field.clone(), 1, 240, |s, v| {
            s.snooze_minutes = v
        }),
        (st.inputs.idle_field.clone(), 1, 240, |s, v| {
            s.idle_minutes = v
        }),
    ];

    for (field_opt, min, max, setter) in num_fields {
        if let Some(f) = field_opt {
            if !f.isEnabled() {
                f.setTextColor(Some(&NSColor::labelColor()));
                continue;
            }
            match parse_positive_u32(&f.stringValue().to_string(), min, max) {
                Some(v) => {
                    f.setTextColor(Some(&NSColor::labelColor()));
                    setter(&mut st.draft, v);
                }
                None => {
                    f.setTextColor(Some(&NSColor::systemRedColor()));
                    invalid = true;
                }
            }
        }
    }

    let range_updates: Vec<(DayOfWeek, Retained<NSTextField>, Retained<NSTextField>)> =
        st.inputs.range_fields.clone();

    for (day, from_f, to_f) in range_updates {
        if !from_f.isEnabled() {
            from_f.setTextColor(Some(&NSColor::labelColor()));
            to_f.setTextColor(Some(&NSColor::labelColor()));
            continue;
        }
        let from_opt = parse_hm(&from_f.stringValue().to_string());
        let to_opt = parse_hm(&to_f.stringValue().to_string());
        match from_opt {
            Some(_) => from_f.setTextColor(Some(&NSColor::labelColor())),
            None => {
                from_f.setTextColor(Some(&NSColor::systemRedColor()));
                invalid = true;
            }
        }
        match to_opt {
            Some(_) => to_f.setTextColor(Some(&NSColor::labelColor())),
            None => {
                to_f.setTextColor(Some(&NSColor::systemRedColor()));
                invalid = true;
            }
        }
        let sched = st.draft.schedule_mut(day);
        if let Some(from) = from_opt {
            sched.from_minutes = from;
        }
        if let Some(to) = to_opt {
            sched.to_minutes = to;
        }
    }

    st.has_invalid_inputs = invalid;
}

fn update_dirty_state(state: &Rc<RefCell<SettingsUiState>>) {
    let st = state.borrow();
    if st.has_invalid_inputs {
        if let Some(btn) = &st.save_button {
            btn.setEnabled(false);
        }
        if let Some(lbl) = &st.saved_label {
            lbl.setStringValue(&NSString::from_str("Geçersiz değer"));
            lbl.setTextColor(Some(&NSColor::systemRedColor()));
            lbl.setHidden(false);
        }
        return;
    }

    let dirty = st.draft != st.saved;
    if let Some(btn) = &st.save_button {
        btn.setEnabled(dirty);
    }
    if dirty {
        if let Some(lbl) = &st.saved_label {
            lbl.setHidden(true);
        }
    }
}

fn handle_save_clicked(state: &Rc<RefCell<SettingsUiState>>) {
    let window = state.borrow().window.clone();
    window.makeFirstResponder(None);

    sync_text_inputs_to_draft(state);
    if state.borrow().has_invalid_inputs {
        update_dirty_state(state);
        return;
    }

    let wake_fn = {
        let mut st = state.borrow_mut();
        let saved = st.draft.clone();
        st.saved = saved.clone();
        st.pending_events
            .push(SettingsUiEvent::SaveSettings(saved));
        if let Some(btn) = &st.save_button {
            btn.setEnabled(false);
        }
        if let Some(lbl) = &st.saved_label {
            lbl.setStringValue(&NSString::from_str("Ayarlar kaydedildi"));
            lbl.setTextColor(Some(&NSColor::secondaryLabelColor()));
            lbl.setHidden(false);
        }
        st.wake_fn
    };
    dispatch_to_main(wake_fn);
    rebuild_all_tabs(state);
}

fn make_switch<F: Fn(bool) + 'static>(
    mtm: MainThreadMarker,
    x: f64,
    y: f64,
    checked: bool,
    disabled: bool,
    handlers: &mut Vec<Retained<ActionHandler>>,
    on_toggle: F,
) -> Retained<NSSwitch> {
    let sw = NSSwitch::initWithFrame(
        NSSwitch::alloc(mtm),
        NSRect::new(NSPoint::new(x, y), NSSize::new(38.0, 22.0)),
    );
    sw.setState(if checked {
        NSControlStateValueOn
    } else {
        NSControlStateValueOff
    });
    sw.setEnabled(!disabled);
    let sw_clone = sw.clone();
    attach_control_action(mtm, &sw, handlers, move || {
        on_toggle(sw_clone.state() == NSControlStateValueOn);
    });
    sw
}

fn make_input_field<F: Fn() + 'static>(
    mtm: MainThreadMarker,
    frame: NSRect,
    value: &str,
    disabled: bool,
    delegate: Option<&Retained<TextChangeDelegate>>,
    handlers: &mut Vec<Retained<ActionHandler>>,
    on_commit: F,
) -> Retained<NSTextField> {
    let field = NSTextField::initWithFrame(NSTextField::alloc(mtm), frame);
    field.setStringValue(&NSString::from_str(value));
    field.setFont(Some(&NSFont::systemFontOfSize(13.0)));
    field.setEnabled(!disabled);
    if let Some(del) = delegate {
        let proto: &ProtocolObject<dyn NSTextFieldDelegate> = ProtocolObject::from_ref(&**del);
        unsafe {
            field.setDelegate(Some(proto));
        }
    }
    attach_control_action(mtm, &field, handlers, on_commit);
    field
}

fn rebuild_all_tabs(state: &Rc<RefCell<SettingsUiState>>) {
    let (
        mtm,
        general_scroll,
        general_doc,
        hours_scroll,
        hours_doc,
        system_scroll,
        system_doc,
        draft,
    ) = {
        let mut st = state.borrow_mut();
        st.tab_handlers.clear();
        st.inputs = LiveInputs::empty();
        let Some(tabs) = &st.tabs else {
            return;
        };
        (
            st.mtm,
            tabs.general_scroll.clone(),
            tabs.general_doc.clone(),
            tabs.hours_scroll.clone(),
            tabs.hours_doc.clone(),
            tabs.system_scroll.clone(),
            tabs.system_doc.clone(),
            st.draft.clone(),
        )
    };

    let gen_origin = general_scroll.contentView().bounds().origin;
    let hrs_origin = hours_scroll.contentView().bounds().origin;
    let sys_origin = system_scroll.contentView().bounds().origin;

    clear_subviews(&general_doc);
    clear_subviews(&hours_doc);
    clear_subviews(&system_doc);

    build_general_tab(mtm, &general_doc, &draft, state);
    build_hours_tab(mtm, &hours_doc, &draft, state);
    build_system_tab(mtm, &system_doc, &draft, state);

    general_doc.scrollPoint(gen_origin);
    hours_doc.scrollPoint(hrs_origin);
    system_doc.scrollPoint(sys_origin);
}

fn mutate_and_refresh<F: FnOnce(&mut Settings)>(state: &Rc<RefCell<SettingsUiState>>, f: F) {
    sync_text_inputs_to_draft(state);
    {
        let mut st = state.borrow_mut();
        f(&mut st.draft);
    }
    rebuild_all_tabs(state);
    update_dirty_state(state);
}

fn update_theme_preview_in_place(state: &Rc<RefCell<SettingsUiState>>, sync_wells: bool) {
    let st = state.borrow();
    let bg = &st.draft.accent_color;
    let fg = &st.draft.text_color;
    let bg_col = ns_color_from_hex(bg, 1.0);
    let fg_col = ns_color_from_hex(fg, 1.0);

    if let Some(card) = &st.inputs.theme_card {
        card.setFillColor(&bg_col);
    }
    for lbl in &st.inputs.theme_labels {
        lbl.setTextColor(Some(&fg_col));
    }
    if let Some(lbl) = &st.inputs.accent_hex_label {
        lbl.setStringValue(&NSString::from_str(bg));
    }
    if let Some(lbl) = &st.inputs.text_hex_label {
        lbl.setStringValue(&NSString::from_str(fg));
    }
    if sync_wells {
        if let Some(well) = &st.inputs.accent_well {
            well.setColor(&bg_col);
        }
        if let Some(well) = &st.inputs.text_well {
            well.setColor(&fg_col);
        }
    }
}

fn build_general_tab(
    mtm: MainThreadMarker,
    doc: &FlippedView,
    draft: &Settings,
    state: &Rc<RefCell<SettingsUiState>>,
) {
    let card_w = doc.frame().size.width - 24.0;
    let mut y = 12.0;

    // 1. Hydration & Reminder card
    let card_h = 330.0;
    let card = make_card_box(
        mtm,
        NSRect::new(NSPoint::new(12.0, y), NSSize::new(card_w, card_h)),
    );
    let inner = FlippedView::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(card_w, card_h)),
    );
    inner.addSubview(&make_bold_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 14.0), NSSize::new(260.0, 22.0)),
        "Su Hedefi & Hatırlatma",
        14.0,
    ));

    {
        let mut st = state.borrow_mut();
        let text_del = st.text_delegate.clone();
        let weak = Rc::downgrade(state);
        inner.addSubview(&make_switch(
            mtm,
            card_w - 56.0,
            12.0,
            draft.enabled,
            false,
            &mut st.tab_handlers,
            move |on| {
                if let Some(rc) = weak.upgrade() {
                    mutate_and_refresh(&rc, |s| s.enabled = on);
                }
            },
        ));

        let half_w = (card_w - 44.0) / 2.0;

        // Row 1: Daily goal & Cup size
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0, 48.0), NSSize::new(half_w, 18.0)),
            "Günlük hedef (ml)",
            12.5,
        ));
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0 + half_w + 12.0, 48.0), NSSize::new(half_w, 18.0)),
            "Varsayılan bardak (ml)",
            12.5,
        ));

        let weak_goal = Rc::downgrade(state);
        let goal_f = make_input_field(
            mtm,
            NSRect::new(NSPoint::new(16.0, 70.0), NSSize::new(half_w, 24.0)),
            &draft.daily_goal_ml.to_string(),
            false,
            text_del.as_ref(),
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_goal.upgrade() {
                    sync_text_inputs_to_draft(&rc);
                    update_dirty_state(&rc);
                }
            },
        );
        inner.addSubview(&goal_f);
        st.inputs.daily_goal_field = Some(goal_f);

        let weak_cup = Rc::downgrade(state);
        let cup_f = make_input_field(
            mtm,
            NSRect::new(NSPoint::new(16.0 + half_w + 12.0, 70.0), NSSize::new(half_w, 24.0)),
            &draft.cup_size_ml.to_string(),
            false,
            text_del.as_ref(),
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_cup.upgrade() {
                    sync_text_inputs_to_draft(&rc);
                    update_dirty_state(&rc);
                }
            },
        );
        inner.addSubview(&cup_f);
        st.inputs.cup_size_field = Some(cup_f);

        // Row 2: Interval, Snooze, Style
        let col_w = (card_w - 56.0) / 3.0;
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0, 108.0), NSSize::new(col_w, 18.0)),
            "Hatırlatma aralığı (dk)",
            12.5,
        ));
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0 + col_w + 12.0, 108.0), NSSize::new(col_w, 18.0)),
            "Erteleme süresi (dk)",
            12.5,
        ));
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0 + (col_w + 12.0) * 2.0, 108.0), NSSize::new(col_w, 18.0)),
            "Bildirim şekli",
            12.5,
        ));

        let weak_int = Rc::downgrade(state);
        let int_f = make_input_field(
            mtm,
            NSRect::new(NSPoint::new(16.0, 130.0), NSSize::new(col_w, 24.0)),
            &draft.reminder_interval_minutes.to_string(),
            !draft.enabled,
            text_del.as_ref(),
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_int.upgrade() {
                    sync_text_inputs_to_draft(&rc);
                    update_dirty_state(&rc);
                }
            },
        );
        inner.addSubview(&int_f);
        st.inputs.interval_field = Some(int_f);

        let weak_snz = Rc::downgrade(state);
        let snz_f = make_input_field(
            mtm,
            NSRect::new(NSPoint::new(16.0 + col_w + 12.0, 130.0), NSSize::new(col_w, 24.0)),
            &draft.snooze_minutes.to_string(),
            !draft.enabled,
            text_del.as_ref(),
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_snz.upgrade() {
                    sync_text_inputs_to_draft(&rc);
                    update_dirty_state(&rc);
                }
            },
        );
        inner.addSubview(&snz_f);
        st.inputs.snooze_field = Some(snz_f);

        let popup = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(
                NSPoint::new(16.0 + (col_w + 12.0) * 2.0, 129.0),
                NSSize::new(col_w, 26.0),
            ),
            false,
        );
        popup.addItemWithTitle(&NSString::from_str("Ekran kartı"));
        popup.addItemWithTitle(&NSString::from_str("Sistem bildirimi"));
        popup.selectItemAtIndex(match draft.reminder_style {
            ReminderStyle::Popup => 0,
            ReminderStyle::Notification => 1,
        });
        popup.setEnabled(draft.enabled);
        let popup_clone = popup.clone();
        let weak_style = Rc::downgrade(state);
        attach_control_action(mtm, &popup, &mut st.tab_handlers, move || {
            let style = if popup_clone.indexOfSelectedItem() == 1 {
                ReminderStyle::Notification
            } else {
                ReminderStyle::Popup
            };
            if let Some(rc) = weak_style.upgrade() {
                mutate_and_refresh(&rc, |s| s.reminder_style = style);
            }
        });
        inner.addSubview(&popup);

        // Row 3: Title & Message
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0, 170.0), NSSize::new(200.0, 18.0)),
            "Hatırlatma başlığı",
            12.5,
        ));
        let weak_t = Rc::downgrade(state);
        let title_f = make_input_field(
            mtm,
            NSRect::new(NSPoint::new(16.0, 192.0), NSSize::new(card_w - 32.0, 24.0)),
            &draft.reminder_title,
            !draft.enabled,
            text_del.as_ref(),
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_t.upgrade() {
                    sync_text_inputs_to_draft(&rc);
                    update_dirty_state(&rc);
                }
            },
        );
        inner.addSubview(&title_f);
        st.inputs.title_field = Some(title_f);

        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0, 230.0), NSSize::new(200.0, 18.0)),
            "Hatırlatma mesajı",
            12.5,
        ));
        let weak_m = Rc::downgrade(state);
        let msg_f = make_input_field(
            mtm,
            NSRect::new(NSPoint::new(16.0, 252.0), NSSize::new(card_w - 32.0, 24.0)),
            &draft.reminder_message,
            !draft.enabled,
            text_del.as_ref(),
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_m.upgrade() {
                    sync_text_inputs_to_draft(&rc);
                    update_dirty_state(&rc);
                }
            },
        );
        inner.addSubview(&msg_f);
        st.inputs.message_field = Some(msg_f);

        inner.addSubview(&make_secondary_label(
            mtm,
            NSRect::new(NSPoint::new(16.0, 290.0), NSSize::new(card_w - 32.0, 18.0)),
            "İpucu: Menü çubuğundan +1 Bardak ile hızlıca su ekleyebilirsin.",
            11.5,
        ));
    }

    card.setContentView(Some(&inner));
    doc.addSubview(&card);
    y += card_h + 14.0;

    // 2. Smart pause card
    let smart_h = 114.0;
    let smart_card = make_card_box(
        mtm,
        NSRect::new(NSPoint::new(12.0, y), NSSize::new(card_w, smart_h)),
    );
    let inner = FlippedView::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(card_w, smart_h)),
    );
    inner.addSubview(&make_bold_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 12.0), NSSize::new(260.0, 20.0)),
        "Akıllı Duraklatma",
        14.0,
    ));
    inner.addSubview(&make_secondary_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 34.0), NSSize::new(card_w - 84.0, 18.0)),
        "Bilgisayar başında değilken veya ekran kilitliyken hatırlatmayı duraklat.",
        11.5,
    ));
    {
        let mut st = state.borrow_mut();
        let text_del = st.text_delegate.clone();
        let weak = Rc::downgrade(state);
        inner.addSubview(&make_switch(
            mtm,
            card_w - 56.0,
            12.0,
            draft.smart_pause_on_idle,
            false,
            &mut st.tab_handlers,
            move |on| {
                if let Some(rc) = weak.upgrade() {
                    mutate_and_refresh(&rc, |s| s.smart_pause_on_idle = on);
                }
            },
        ));
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0, 68.0), NSSize::new(220.0, 18.0)),
            "Boşta kalma süresi (dk)",
            12.5,
        ));
        let weak_idle = Rc::downgrade(state);
        let idle_f = make_input_field(
            mtm,
            NSRect::new(NSPoint::new(240.0, 65.0), NSSize::new(100.0, 24.0)),
            &draft.idle_minutes.to_string(),
            !draft.smart_pause_on_idle,
            text_del.as_ref(),
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_idle.upgrade() {
                    sync_text_inputs_to_draft(&rc);
                    update_dirty_state(&rc);
                }
            },
        );
        inner.addSubview(&idle_f);
        st.inputs.idle_field = Some(idle_f);
    }
    smart_card.setContentView(Some(&inner));
    doc.addSubview(&smart_card);
    y += smart_h + 16.0;

    doc.setFrameSize(NSSize::new(doc.frame().size.width, y.max(540.0)));
}

fn build_hours_tab(
    mtm: MainThreadMarker,
    doc: &FlippedView,
    draft: &Settings,
    state: &Rc<RefCell<SettingsUiState>>,
) {
    let card_w = doc.frame().size.width - 24.0;
    let card_h = 70.0 + (DayOfWeek::all().len() as f64) * 38.0 + 14.0;
    let card = make_card_box(
        mtm,
        NSRect::new(NSPoint::new(12.0, 12.0), NSSize::new(card_w, card_h)),
    );
    let inner = FlippedView::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(card_w, card_h)),
    );

    inner.addSubview(&make_bold_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 12.0), NSSize::new(240.0, 20.0)),
        "Aktif Hatırlatma Saatleri",
        14.0,
    ));
    inner.addSubview(&make_secondary_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 34.0), NSSize::new(card_w - 84.0, 18.0)),
        "Yalnızca belirlediğin saat aralığında su hatırlatması al.",
        11.5,
    ));
    {
        let mut st = state.borrow_mut();
        let weak = Rc::downgrade(state);
        inner.addSubview(&make_switch(
            mtm,
            card_w - 56.0,
            12.0,
            draft.working_hours_enabled,
            !draft.enabled,
            &mut st.tab_handlers,
            move |on| {
                if let Some(rc) = weak.upgrade() {
                    mutate_and_refresh(&rc, |s| s.working_hours_enabled = on);
                }
            },
        ));
    }

    let mut y = 70.0;
    for &day in DayOfWeek::all() {
        let sched = draft.schedule(day);
        let mut st = state.borrow_mut();
        let text_del = st.text_delegate.clone();
        let weak = Rc::downgrade(state);
        inner.addSubview(&make_switch(
            mtm,
            16.0,
            y + 2.0,
            sched.enabled,
            !draft.working_hours_enabled,
            &mut st.tab_handlers,
            move |on| {
                if let Some(rc) = weak.upgrade() {
                    mutate_and_refresh(&rc, |s| s.schedule_mut(day).enabled = on);
                }
            },
        ));
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(62.0, y + 4.0), NSSize::new(100.0, 18.0)),
            day.label(),
            13.0,
        ));

        if sched.enabled {
            let weak_f = Rc::downgrade(state);
            let from_f = make_input_field(
                mtm,
                NSRect::new(NSPoint::new(172.0, y + 1.0), NSSize::new(66.0, 24.0)),
                &format_hm(sched.from_minutes),
                !draft.working_hours_enabled,
                text_del.as_ref(),
                &mut st.tab_handlers,
                move || {
                    if let Some(rc) = weak_f.upgrade() {
                        sync_text_inputs_to_draft(&rc);
                        update_dirty_state(&rc);
                    }
                },
            );
            inner.addSubview(&from_f);

            inner.addSubview(&make_label(
                mtm,
                NSRect::new(NSPoint::new(244.0, y + 4.0), NSSize::new(14.0, 18.0)),
                "–",
                13.0,
            ));

            let weak_t = Rc::downgrade(state);
            let to_f = make_input_field(
                mtm,
                NSRect::new(NSPoint::new(260.0, y + 1.0), NSSize::new(66.0, 24.0)),
                &format_hm(sched.to_minutes),
                !draft.working_hours_enabled,
                text_del.as_ref(),
                &mut st.tab_handlers,
                move || {
                    if let Some(rc) = weak_t.upgrade() {
                        sync_text_inputs_to_draft(&rc);
                        update_dirty_state(&rc);
                    }
                },
            );
            inner.addSubview(&to_f);
            st.inputs.range_fields.push((day, from_f, to_f));

            let weak_all = Rc::downgrade(state);
            let apply_btn = make_button(
                mtm,
                NSRect::new(NSPoint::new(340.0, y), NSSize::new(118.0, 26.0)),
                "Tümüne uygula",
                &mut st.tab_handlers,
                move || {
                    if let Some(rc) = weak_all.upgrade() {
                        mutate_and_refresh(&rc, |s| {
                            let src = s.schedule(day).clone();
                            for &d in DayOfWeek::all() {
                                *s.schedule_mut(d) = src.clone();
                            }
                        });
                    }
                },
            );
            apply_btn.setEnabled(draft.working_hours_enabled);
            inner.addSubview(&apply_btn);
        }

        y += 38.0;
    }

    card.setContentView(Some(&inner));
    doc.addSubview(&card);
    doc.setFrameSize(NSSize::new(doc.frame().size.width, (card_h + 28.0).max(540.0)));
}

fn build_system_tab(
    mtm: MainThreadMarker,
    doc: &FlippedView,
    draft: &Settings,
    state: &Rc<RefCell<SettingsUiState>>,
) {
    let card_w = doc.frame().size.width - 24.0;
    let mut y = 12.0;

    // 1. Theme card
    let theme_h = 152.0;
    let theme_card = make_card_box(
        mtm,
        NSRect::new(NSPoint::new(12.0, y), NSSize::new(card_w, theme_h)),
    );
    theme_card.setFillColor(&ns_color_from_hex(&draft.accent_color, 1.0));
    let inner = FlippedView::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(card_w, theme_h)),
    );
    let text_col = ns_color_from_hex(&draft.text_color, 1.0);

    let title_lbl = make_bold_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 14.0), NSSize::new(200.0, 22.0)),
        "Tema Rengi",
        14.0,
    );
    title_lbl.setTextColor(Some(&text_col));
    inner.addSubview(&title_lbl);

    let accent_lbl = make_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 46.0), NSSize::new(160.0, 18.0)),
        "Kart rengi",
        12.5,
    );
    accent_lbl.setTextColor(Some(&text_col));
    inner.addSubview(&accent_lbl);

    let txt_lbl = make_label(
        mtm,
        NSRect::new(NSPoint::new(220.0, 46.0), NSSize::new(160.0, 18.0)),
        "Yazı rengi",
        12.5,
    );
    txt_lbl.setTextColor(Some(&text_col));
    inner.addSubview(&txt_lbl);

    {
        let mut st = state.borrow_mut();

        let accent_well = NSColorWell::initWithFrame(
            NSColorWell::alloc(mtm),
            NSRect::new(NSPoint::new(16.0, 68.0), NSSize::new(72.0, 32.0)),
        );
        accent_well.setColor(&ns_color_from_hex(&draft.accent_color, 1.0));
        let accent_clone = accent_well.clone();
        let weak_a = Rc::downgrade(state);
        attach_control_action(mtm, &accent_well, &mut st.tab_handlers, move || {
            let hex = hex_from_ns_color(&accent_clone.color());
            if let Some(rc) = weak_a.upgrade() {
                rc.borrow_mut().draft.accent_color = hex;
                update_theme_preview_in_place(&rc, false);
                update_dirty_state(&rc);
            }
        });
        inner.addSubview(&accent_well);

        let accent_hex = make_label(
            mtm,
            NSRect::new(NSPoint::new(96.0, 74.0), NSSize::new(90.0, 18.0)),
            &draft.accent_color,
            12.5,
        );
        accent_hex.setTextColor(Some(&text_col));
        inner.addSubview(&accent_hex);

        let text_well = NSColorWell::initWithFrame(
            NSColorWell::alloc(mtm),
            NSRect::new(NSPoint::new(220.0, 68.0), NSSize::new(72.0, 32.0)),
        );
        text_well.setColor(&ns_color_from_hex(&draft.text_color, 1.0));
        let text_clone = text_well.clone();
        let weak_t = Rc::downgrade(state);
        attach_control_action(mtm, &text_well, &mut st.tab_handlers, move || {
            let hex = hex_from_ns_color(&text_clone.color());
            if let Some(rc) = weak_t.upgrade() {
                rc.borrow_mut().draft.text_color = hex;
                update_theme_preview_in_place(&rc, false);
                update_dirty_state(&rc);
            }
        });
        inner.addSubview(&text_well);

        let text_hex = make_label(
            mtm,
            NSRect::new(NSPoint::new(300.0, 74.0), NSSize::new(90.0, 18.0)),
            &draft.text_color,
            12.5,
        );
        text_hex.setTextColor(Some(&text_col));
        inner.addSubview(&text_hex);

        let weak_r = Rc::downgrade(state);
        let reset_btn = make_button(
            mtm,
            NSRect::new(NSPoint::new(16.0, 110.0), NSSize::new(118.0, 28.0)),
            "Varsayılana dön",
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_r.upgrade() {
                    {
                        let mut st = rc.borrow_mut();
                        let def = Settings::default();
                        st.draft.accent_color = def.accent_color;
                        st.draft.text_color = def.text_color;
                    }
                    update_theme_preview_in_place(&rc, true);
                    update_dirty_state(&rc);
                }
            },
        );
        reset_btn.setBezelStyle(NSBezelStyle::Push);
        inner.addSubview(&reset_btn);

        st.inputs.theme_card = Some(theme_card.clone());
        st.inputs.theme_labels = vec![
            title_lbl,
            accent_lbl,
            txt_lbl,
            accent_hex.clone(),
            text_hex.clone(),
        ];
        st.inputs.accent_hex_label = Some(accent_hex);
        st.inputs.text_hex_label = Some(text_hex);
        st.inputs.accent_well = Some(accent_well);
        st.inputs.text_well = Some(text_well);
    }

    theme_card.setContentView(Some(&inner));
    doc.addSubview(&theme_card);
    y += theme_h + 14.0;

    // 2. Sound card
    let audio_h = 114.0;
    let audio_card = make_card_box(
        mtm,
        NSRect::new(NSPoint::new(12.0, y), NSSize::new(card_w, audio_h)),
    );
    let inner = FlippedView::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(card_w, audio_h)),
    );
    inner.addSubview(&make_bold_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 12.0), NSSize::new(200.0, 20.0)),
        "Bildirim Sesi",
        14.0,
    ));

    let half_w = (card_w - 44.0) / 2.0;
    inner.addSubview(&make_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 42.0), NSSize::new(half_w, 18.0)),
        "Ses efekti",
        12.5,
    ));
    inner.addSubview(&make_label(
        mtm,
        NSRect::new(NSPoint::new(16.0 + half_w + 12.0, 42.0), NSSize::new(half_w, 18.0)),
        "Ses seviyesi",
        12.5,
    ));

    {
        let mut st = state.borrow_mut();
        let popup = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(NSPoint::new(16.0, 66.0), NSSize::new(half_w - 86.0, 26.0)),
            false,
        );
        for s in SoundType::all() {
            popup.addItemWithTitle(&NSString::from_str(s.label()));
        }
        let sel_idx = SoundType::all()
            .iter()
            .position(|&s| s == draft.sound_type)
            .unwrap_or(1) as isize;
        popup.selectItemAtIndex(sel_idx);
        let popup_clone = popup.clone();
        let weak_s = Rc::downgrade(state);
        attach_control_action(mtm, &popup, &mut st.tab_handlers, move || {
            let idx = popup_clone.indexOfSelectedItem() as usize;
            let chosen = SoundType::all().get(idx).copied().unwrap_or(SoundType::Drop);
            if let Some(rc) = weak_s.upgrade() {
                let (vol, wake_fn) = {
                    let mut st = rc.borrow_mut();
                    st.draft.sound_type = chosen;
                    if let Some(btn) = &st.inputs.preview_button {
                        btn.setEnabled(chosen != SoundType::None);
                    }
                    (st.draft.sound_volume as f32, st.wake_fn)
                };
                if chosen != SoundType::None {
                    rc.borrow_mut()
                        .pending_events
                        .push(SettingsUiEvent::PreviewSound {
                            sound: chosen,
                            volume: vol,
                        });
                    dispatch_to_main(wake_fn);
                }
                update_dirty_state(&rc);
            }
        });
        inner.addSubview(&popup);

        let weak_prev = Rc::downgrade(state);
        let preview_btn = make_button(
            mtm,
            NSRect::new(
                NSPoint::new(16.0 + half_w - 78.0, 65.0),
                NSSize::new(78.0, 28.0),
            ),
            "Dinle",
            &mut st.tab_handlers,
            move || {
                if let Some(rc) = weak_prev.upgrade() {
                    let wake_fn = {
                        let mut st = rc.borrow_mut();
                        let sound = st.draft.sound_type;
                        let volume = st.draft.sound_volume as f32;
                        st.pending_events
                            .push(SettingsUiEvent::PreviewSound { sound, volume });
                        st.wake_fn
                    };
                    dispatch_to_main(wake_fn);
                }
            },
        );
        preview_btn.setEnabled(draft.sound_type != SoundType::None);
        inner.addSubview(&preview_btn);
        st.inputs.preview_button = Some(preview_btn);

        let slider = NSSlider::initWithFrame(
            NSSlider::alloc(mtm),
            NSRect::new(
                NSPoint::new(16.0 + half_w + 12.0, 66.0),
                NSSize::new(half_w - 48.0, 24.0),
            ),
        );
        slider.setMinValue(0.0);
        slider.setMaxValue(1.0);
        slider.setDoubleValue(draft.sound_volume);
        slider.setContinuous(true);
        let slider_clone = slider.clone();
        let weak_vol = Rc::downgrade(state);
        attach_control_action(mtm, &slider, &mut st.tab_handlers, move || {
            let v = (slider_clone.doubleValue() * 100.0).round() / 100.0;
            if let Some(rc) = weak_vol.upgrade() {
                {
                    let mut st = rc.borrow_mut();
                    st.draft.sound_volume = v;
                    if let Some(lbl) = &st.inputs.volume_label {
                        lbl.setStringValue(&NSString::from_str(&format!(
                            "{}%",
                            (v * 100.0).round() as i32
                        )));
                    }
                }
                update_dirty_state(&rc);
            }
        });
        inner.addSubview(&slider);

        let vol_lbl = make_secondary_label(
            mtm,
            NSRect::new(
                NSPoint::new(card_w - 58.0, 68.0),
                NSSize::new(42.0, 18.0),
            ),
            &format!("{}%", (draft.sound_volume * 100.0).round() as i32),
            12.5,
        );
        vol_lbl.setAlignment(NSTextAlignment::Right);
        inner.addSubview(&vol_lbl);
        st.inputs.volume_label = Some(vol_lbl);
    }

    audio_card.setContentView(Some(&inner));
    doc.addSubview(&audio_card);
    y += audio_h + 14.0;

    // 3. Menu Bar & Startup card
    let sys_h = 152.0;
    let sys_card = make_card_box(
        mtm,
        NSRect::new(NSPoint::new(12.0, y), NSSize::new(card_w, sys_h)),
    );
    let inner = FlippedView::new(
        mtm,
        NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(card_w, sys_h)),
    );
    inner.addSubview(&make_bold_label(
        mtm,
        NSRect::new(NSPoint::new(16.0, 12.0), NSSize::new(240.0, 20.0)),
        "Menü Çubuğu & Başlangıç",
        14.0,
    ));

    {
        let mut st = state.borrow_mut();
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(16.0, 48.0), NSSize::new(180.0, 18.0)),
            "Menü çubuğu metni",
            12.5,
        ));
        let popup = NSPopUpButton::initWithFrame_pullsDown(
            NSPopUpButton::alloc(mtm),
            NSRect::new(NSPoint::new(196.0, 44.0), NSSize::new(260.0, 26.0)),
            false,
        );
        for mode in TrayDisplayMode::all() {
            popup.addItemWithTitle(&NSString::from_str(mode.label()));
        }
        let sel_idx = TrayDisplayMode::all()
            .iter()
            .position(|&m| m == draft.tray_display_mode)
            .unwrap_or(0) as isize;
        popup.selectItemAtIndex(sel_idx);
        let popup_clone = popup.clone();
        let weak_mode = Rc::downgrade(state);
        attach_control_action(mtm, &popup, &mut st.tab_handlers, move || {
            let idx = popup_clone.indexOfSelectedItem() as usize;
            let mode = TrayDisplayMode::all()
                .get(idx)
                .copied()
                .unwrap_or(TrayDisplayMode::CupsAndGoal);
            if let Some(rc) = weak_mode.upgrade() {
                mutate_and_refresh(&rc, |s| s.tray_display_mode = mode);
            }
        });
        inner.addSubview(&popup);

        let weak_auto = Rc::downgrade(state);
        inner.addSubview(&make_switch(
            mtm,
            16.0,
            96.0,
            draft.auto_launch,
            false,
            &mut st.tab_handlers,
            move |on| {
                if let Some(rc) = weak_auto.upgrade() {
                    mutate_and_refresh(&rc, |s| s.auto_launch = on);
                }
            },
        ));
        inner.addSubview(&make_label(
            mtm,
            NSRect::new(NSPoint::new(62.0, 98.0), NSSize::new(340.0, 18.0)),
            "Mac açıldığında otomatik başlat",
            12.5,
        ));
    }

    sys_card.setContentView(Some(&inner));
    doc.addSubview(&sys_card);
    y += sys_h + 16.0;

    doc.setFrameSize(NSSize::new(doc.frame().size.width, y.max(540.0)));
}
