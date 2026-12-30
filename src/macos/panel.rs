use objc2::{
    MainThreadOnly,
    rc::Retained,
    runtime::{ProtocolObject, Sel},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{MainThreadMarker, NSPoint, NSRect, NSSize, NSString, ns_string};
use std::cell::{Cell, OnceCell};
use wheelkit::{Sample, Settings};

use super::{Delegate, input};

const W: f64 = 530.0;
const H: f64 = 676.0;
const ROW_X: f64 = 75.0;
const MUTED: f64 = 0.0;
const BOLD: f64 = 0.30;

type Label = Retained<NSTextField>;

pub struct Panel {
    pub window: Retained<NSWindow>,
    settings: Retained<NSView>,
    diagnostic: OnceCell<Diagnostics>,
    can_sample: Cell<bool>,
    switches: [Retained<NSSwitch>; 5],
    slider: Retained<NSSlider>,
    amount: Label,
    dot: Retained<NSBox>,
    status: Label,
    primary: Retained<NSButton>,
    message: Label,
    chips: Retained<NSView>,
}

struct Diagnostics {
    view: Retained<NSView>,
    start: Retained<NSButton>,
    before: Label,
    after: Label,
    summary: Label,
    conflicts: Label,
}

/// Frame coordinates are in points measured from the top of each surface.
struct Surface<'a> {
    delegate: &'a Delegate,
    view: Retained<NSView>,
    height: f64,
}

impl Surface<'_> {
    fn mtm(&self) -> MainThreadMarker {
        self.delegate.mtm()
    }

    fn put(&self, view: &NSView, x: f64, top: f64, w: f64, h: f64) {
        view.setFrame(NSRect::new(
            NSPoint::new(x, self.height - top - h),
            NSSize::new(w, h),
        ));
        self.view.addSubview(view);
    }

    fn group(&self, x: f64, top: f64, w: f64, h: f64) -> Self {
        let view = NSView::new(self.mtm());
        self.put(&view, x, top, w, h);
        Self {
            delegate: self.delegate,
            view,
            height: h,
        }
    }

    fn label(&self, text: &str, x: f64, y: f64, w: f64, size: f64, weight: f64) -> Label {
        let label = NSTextField::labelWithString(&NSString::from_str(text), self.mtm());
        label.setFont(Some(&NSFont::systemFontOfSize_weight(size, weight)));
        if weight == MUTED {
            label.setTextColor(Some(&NSColor::secondaryLabelColor()));
        }
        label.sizeToFit();
        let height = label.frame().size.height.max((size * 1.35).ceil());
        self.put(&label, x, (y - height * 0.5).round(), w, height);
        label
    }

    fn background(&self, rect: [f64; 4], radius: f64, color: &NSColor) -> Retained<NSBox> {
        let b = NSBox::new(self.mtm());
        b.setBoxType(NSBoxType::Custom);
        b.setTitlePosition(NSTitlePosition::NoTitle);
        b.setCornerRadius(radius);
        b.setBorderWidth(0.0);
        b.setBorderColor(&NSColor::clearColor());
        b.setFillColor(color);
        let [x, top, w, h] = rect;
        self.put(&b, x, top, w, h);
        b
    }

    fn card(&self, top: f64, height: f64) {
        let b = self.background(
            [0., top, 482., height],
            13.,
            &NSColor::controlBackgroundColor(),
        );
        b.setBorderColor(&NSColor::separatorColor());
        b.setBorderWidth(0.75);
    }

    fn rule(&self, x: f64, y: f64, width: f64) {
        self.background([x, y, width, 0.75], 0., &NSColor::separatorColor());
    }

    fn symbol(&self, name: &str, x: f64, y: f64, size: f64) {
        let image = NSImage::imageWithSystemSymbolName_accessibilityDescription(
            &NSString::from_str(name),
            None,
        );
        let icon = NSImageView::new(self.mtm());
        icon.setImage(image.as_deref());
        icon.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        icon.setContentTintColor(Some(&NSColor::systemBlueColor()));
        self.put(&icon, x - size / 2., y - size / 2., size, size);
    }

    fn attach(&self, control: &NSControl, action: Sel) {
        // All targets live as long as the application, actions take one sender.
        unsafe {
            control.setTarget(Some(self.delegate));
            control.setAction(Some(action));
        }
    }

    fn button(&self, title: &str, x: f64, y: f64, w: f64, action: Sel) -> Retained<NSButton> {
        let b = unsafe {
            NSButton::buttonWithTitle_target_action(
                &NSString::from_str(title),
                Some(self.delegate),
                Some(action),
                self.mtm(),
            )
        };
        self.put(&b, x, y - 16., w, 32.);
        b
    }

    fn row(&self, y: f64, symbol: &str, title: &str, help: &str, tag: isize) -> Retained<NSSwitch> {
        self.symbol(symbol, 28., y, 21.);
        self.label(title, 51., y - 10., 370., 14., BOLD);
        self.label(help, 51., y + 10., 377., 12., MUTED);
        let toggle = NSSwitch::new(self.mtm());
        toggle.setControlSize(NSControlSize::Small);
        toggle.setAccessibilityLabel(Some(&NSString::from_str(title)));
        toggle.setToolTip(Some(&NSString::from_str(help)));
        toggle.setTag(tag);
        self.attach(&toggle, sel!(changed:));
        self.put(&toggle, 431., y - 11., 36., 22.);
        toggle
    }
}

impl Panel {
    pub fn new(delegate: &Delegate) -> Self {
        let mtm = delegate.mtm();
        let window = unsafe {
            let w = NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                NSRect::new(NSPoint::ZERO, NSSize::new(W, H)),
                NSWindowStyleMask::Titled
                    | NSWindowStyleMask::Closable
                    | NSWindowStyleMask::Miniaturizable
                    | NSWindowStyleMask::FullSizeContentView,
                NSBackingStoreType::Buffered,
                false,
            );
            w.setReleasedWhenClosed(false);
            w
        };
        window.setDelegate(Some(ProtocolObject::from_ref(delegate)));
        window.setTitle(ns_string!("WheelKit"));
        window.setTitleVisibility(NSWindowTitleVisibility::Hidden);
        window.setTitlebarAppearsTransparent(true);
        window.setMovableByWindowBackground(true);
        window.center();
        let root = Surface {
            delegate,
            view: window.contentView().unwrap(),
            height: H,
        };
        let logo = NSImageView::new(mtm);
        logo.setImage(
            NSApplication::sharedApplication(mtm)
                .applicationIconImage()
                .as_deref(),
        );
        logo.setImageScaling(NSImageScaling::ScaleProportionallyUpOrDown);
        root.put(&logo, 24., 38., 52., 52.);
        root.label("WheelKit", 85., 55., 103., 22., 0.48);
        root.label(env!("CARGO_PKG_VERSION"), 189., 60., 80., 12., MUTED);
        root.label("鼠标滚轮与中键手势", 85., 79., 250., 12., MUTED);
        root.background([432., 50., 74., 28.], 14., &NSColor::quaternaryLabelColor());
        let dot = root.background([443., 60., 7., 7.], 3.5, &NSColor::systemGreenColor());
        let status = root.label("已启用", 456., 64., 50., 12., 0.22);

        let tabs = NSSegmentedControl::new(mtm);
        tabs.setSegmentCount(2);
        tabs.setSegmentDistribution(NSSegmentDistribution::FillEqually);
        tabs.setLabel_forSegment(ns_string!("鼠标设置"), 0);
        tabs.setLabel_forSegment(ns_string!("方向诊断"), 1);
        tabs.setSelectedSegment(0);
        tabs.setControlSize(NSControlSize::Large);
        root.attach(&tabs, sel!(selectTab:));
        root.put(&tabs, 22., 105., 486., 35.);

        let s = root.group(24., 154., 482., 422.);
        s.card(0., 160.);
        let reverse = s.row(
            33.,
            "arrow.up.arrow.down",
            "反转垂直滚轮",
            "相对系统方向反转，触控板和横向滚动不变。",
            0,
        );
        s.rule(16., 63., 450.);
        let fixed = s.row(
            94.,
            "ruler",
            "固定滚动距离",
            "从第一格开始等距滚动，关闭后保留系统加速。",
            1,
        );
        s.label("每次", 51., 134., 36., 13., MUTED);
        let slider = NSSlider::new(mtm);
        slider.setMinValue(1.);
        slider.setMaxValue(8.);
        slider.setNumberOfTickMarks(8);
        slider.setAllowsTickMarkValuesOnly(true);
        slider.setContinuous(true);
        slider.setAccessibilityLabel(Some(ns_string!("每次滚动行数")));
        slider.setTag(5);
        s.attach(&slider, sel!(changed:));
        s.put(&slider, 86., 121., 332., 28.);
        let amount = s.label("5 行", 421., 134., 45., 13., 0.22);
        amount.setAlignment(NSTextAlignment::Right);

        s.card(174., 107.);
        let gestures = s.row(
            207.,
            "computermouse",
            "按住中键拖动",
            "松开前只触发一次，轻点仍是普通中键。",
            2,
        );
        let chips = s.group(16., 237., 450., 29.);
        let launcher = if input::has_launchpad() {
            "启动台"
        } else {
            "应用程序"
        };
        for (i, (direction, title)) in [
            ("left", "左侧桌面"),
            ("right", "右侧桌面"),
            ("up", "调度中心"),
            ("down", launcher),
        ]
        .iter()
        .enumerate()
        {
            let x = i as f64 * 114.5;
            chips.background(
                [x, 0., 106.5, 29.],
                7.,
                &NSColor::systemBlueColor().colorWithAlphaComponent(0.08),
            );
            chips.symbol(&format!("arrow.{direction}"), x + 26., 14.5, 13.);
            chips.label(title, x + 38., 15., 65., 12., 0.12);
        }

        s.card(295., 127.);
        let login = s.row(
            328.,
            "power",
            "登录时自动启动",
            "登录后在后台启用鼠标设置，不弹出窗口。",
            3,
        );
        s.rule(16., 358., 450.);
        let menu = s.row(
            389.,
            "menubar.rectangle",
            "显示菜单栏图标",
            "隐藏后，从「应用程序」打开 WheelKit 即可返回设置。",
            4,
        );

        root.rule(24., 602., 482.);
        let message = root.label("", 24., 637., 288., 12., MUTED);
        let quit = root.button("退出 WheelKit", 312., 637., 113., sel!(quit:));
        quit.setKeyEquivalent(ns_string!("q"));
        let primary = root.button("暂停", 425., 637., 87., sel!(toggle:));
        Self {
            window,
            settings: s.view,
            diagnostic: OnceCell::new(),
            can_sample: Cell::new(false),
            switches: [reverse, fixed, gestures, login, menu],
            slider,
            amount,
            dot,
            status,
            primary,
            message,
            chips: chips.view,
        }
    }

    pub fn select(&self, delegate: &Delegate, diagnostic: bool) {
        self.settings.setHidden(diagnostic);
        if diagnostic {
            let page = self.diagnostic.get_or_init(|| {
                let root = Surface {
                    delegate,
                    view: self.window.contentView().unwrap(),
                    height: H,
                };
                Diagnostics::new(&root)
            });
            page.enable(self.can_sample.get());
            page.show();
        } else if let Some(page) = self.diagnostic.get() {
            page.view.setHidden(true);
        }
    }

    pub fn show_lines(&self, lines: u8) {
        self.amount
            .setStringValue(&NSString::from_str(&format!("{lines} 行")));
    }

    pub fn sync(&self, prefs: Settings, login: bool, menu: bool, state: super::State, note: &str) {
        for (switch, value) in
            self.switches
                .iter()
                .zip([prefs.reverse, prefs.fixed, prefs.gestures, login, menu])
        {
            switch.setState(value as isize);
        }
        self.slider.setIntegerValue(prefs.lines as isize);
        self.slider.setEnabled(prefs.fixed);
        self.show_lines(prefs.lines);
        self.amount
            .setAlphaValue(if prefs.fixed { 1. } else { 0.45 });
        self.chips
            .setAlphaValue(if prefs.gestures { 1. } else { 0.45 });
        self.dot.setFillColor(&state.color());
        self.status
            .setStringValue(&NSString::from_str(state.label()));
        self.primary.setTitle(&NSString::from_str(state.button()));
        self.primary.setEnabled(state != super::State::Inactive);
        let message = if note.is_empty() { state.help() } else { note };
        self.message.setStringValue(&NSString::from_str(message));
        self.message.setToolTip(Some(&NSString::from_str(message)));
        let enabled = state == super::State::Running && (prefs.fixed || prefs.reverse);
        self.can_sample.set(enabled);
        if let Some(page) = self.diagnostic.get() {
            page.enable(enabled);
        }
    }

    pub fn sampling(&self) {
        if let Some(page) = self.diagnostic.get() {
            page.sampling();
        }
    }

    pub fn results(&self, sample: Sample) {
        if let Some(page) = self.diagnostic.get() {
            page.results(sample);
        }
    }
}

impl Diagnostics {
    fn new(root: &Surface<'_>) -> Self {
        let d = root.group(24., 154., 482., 422.);
        d.card(0., 105.);
        d.symbol("waveform.path.ecg", 28., 30., 21.);
        d.label("滚轮方向采样", 51., 30., 250., 14., BOLD);
        let start = d.button("采样 15 秒", 350., 30., 120., sel!(sample:));
        d.label(
            "朝同一方向滚动几格，停两秒，再继续同向滚动。",
            18.,
            62.,
            447.,
            13.,
            0.12,
        );
        d.label(
            "仅在采样期间记录离散滚轮方向，触控板和惯性滚动会被跳过。",
            18.,
            83.,
            447.,
            12.,
            MUTED,
        );
        d.card(119., 184.);
        d.label("处理前", 18., 149., 70., 13., BOLD);
        d.label("处理后", 18., 203., 70., 13., BOLD);
        let before = d.label("—", ROW_X, 149., 388., 17., 0.20);
        let after = d.label("—", ROW_X, 203., 388., 17., 0.20);
        after.setTextColor(Some(&NSColor::systemBlueColor()));
        d.rule(16., 176., 450.);
        d.rule(16., 230., 450.);
        let summary = d.label("尚未采样", 18., 255., 445., 13., 0.18);
        d.label(
            "箭头表示系统事件的垂直方向，按时间顺序显示最近 16 次。",
            18.,
            279.,
            448.,
            12.,
            MUTED,
        );
        d.card(317., 105.);
        d.symbol("slider.horizontal.3", 28., 347., 21.);
        d.label("其他滚轮过滤器", 51., 347., 290., 14., BOLD);
        let conflicts = d.label("", 18., 379., 448., 13., 0.12);
        d.label(
            "如果方向出现回跳，可暂时关闭其他工具的滚轮设置再试。",
            18.,
            400.,
            448.,
            12.,
            MUTED,
        );

        Self {
            view: d.view,
            start,
            before,
            after,
            summary,
            conflicts,
        }
    }

    fn show(&self) {
        self.view.setHidden(false);
        let text = match input::other_filters() {
            Some(0) => "未发现其他可修改滚轮事件的过滤器。".to_owned(),
            Some(n) => format!("发现 {n} 个可能修改滚轮的过滤器，不一定存在冲突。"),
            None => "暂时无法查询系统事件过滤器。".to_owned(),
        };
        self.conflicts.setStringValue(&NSString::from_str(&text));
    }

    fn enable(&self, enabled: bool) {
        let was_enabled = self.start.isEnabled();
        if was_enabled == enabled {
            return;
        }
        self.start.setEnabled(enabled);
        if !enabled {
            self.summary
                .setStringValue(ns_string!("请先启用滚轮反转或固定滚动距离。"));
            self.before.setStringValue(ns_string!("—"));
            self.after.setStringValue(ns_string!("—"));
        } else {
            self.summary.setStringValue(ns_string!("尚未采样"));
        }
    }

    fn sampling(&self) {
        self.start.setTitle(ns_string!("结束采样"));
        self.before.setStringValue(ns_string!("…"));
        self.after.setStringValue(ns_string!("…"));
        self.summary
            .setStringValue(ns_string!("正在采样，结束后显示结果。"));
    }

    fn results(&self, sample: Sample) {
        self.start.setTitle(ns_string!("采样 15 秒"));
        let arrows = |before: bool| {
            if sample.count == 0 {
                return "—".to_owned();
            }
            sample
                .recent()
                .map(|d| {
                    let sign = if before { d.before } else { d.after };
                    if sign > 0 { '↑' } else { '↓' }
                })
                .collect::<String>()
        };
        self.before
            .setStringValue(&NSString::from_str(&arrows(true)));
        self.after
            .setStringValue(&NSString::from_str(&arrows(false)));
        let text = if sample.count == 0 {
            "未收到离散的垂直滚轮事件，请使用带滚轮的鼠标再试。".to_owned()
        } else {
            format!(
                "共 {} 次滚动，处理前方向变化 {} 次。",
                sample.count, sample.changes
            )
        };
        self.summary.setStringValue(&NSString::from_str(&text));
    }
}
