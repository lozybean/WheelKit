mod input;
mod panel;

use std::cell::{Cell, RefCell};

use objc2::{
    DefinedClass, MainThreadOnly, define_class, msg_send,
    rc::{Retained, autoreleasepool},
    runtime::{AnyObject, ProtocolObject},
    sel,
};
use objc2_app_kit::*;
use objc2_foundation::{
    MainThreadMarker, NSAppleEventManager, NSDictionary, NSNotification, NSNumber, NSObject,
    NSObjectProtocol, NSString, NSTimer, NSURL, NSUserDefaults, ns_string,
};
use objc2_service_management::{SMAppService, SMAppServiceStatus};
use wheelkit::Settings;

use input::Worker;
use panel::Panel;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum State {
    #[default]
    Permission,
    Inactive,
    Running,
    Paused,
    Failed,
}

impl State {
    fn label(self) -> &'static str {
        match self {
            Self::Permission => "待授权",
            Self::Inactive => "未开启",
            Self::Running => "已启用",
            Self::Paused => "已暂停",
            Self::Failed => "未连接",
        }
    }
    fn button(self) -> &'static str {
        match self {
            Self::Permission => "去授权",
            Self::Inactive => "启用",
            Self::Running => "暂停",
            Self::Paused => "继续",
            Self::Failed => "重试",
        }
    }
    fn help(self) -> &'static str {
        match self {
            Self::Permission => "请在「隐私与安全性 → 辅助功能」允许 WheelKit。",
            Self::Inactive => "打开任一滚轮或中键设置即可启用。",
            Self::Running => "关闭窗口后，WheelKit 仍会在后台运行。",
            Self::Paused => "已暂停，鼠标使用系统默认行为。",
            Self::Failed => "无法监听鼠标，请检查辅助功能权限后重试。",
        }
    }
    fn color(self) -> Retained<NSColor> {
        match self {
            Self::Running => NSColor::systemGreenColor(),
            Self::Permission | Self::Failed => NSColor::systemOrangeColor(),
            _ => NSColor::secondaryLabelColor(),
        }
    }
}

struct Menu {
    status: Retained<NSStatusItem>,
    toggle: Retained<NSMenuItem>,
}

#[derive(Default)]
struct Model {
    panel: RefCell<Option<Panel>>,
    menu: RefCell<Option<Menu>>,
    state: Cell<State>,
    prefs: Cell<Settings>,
    show_menu: Cell<bool>,
    paused: Cell<bool>,
    worker: RefCell<Option<Worker>>,
    timer: RefCell<Option<Retained<NSTimer>>>,
}

// All model mutations take place on AppKit's main thread. The input worker
// never calls back into the model or waits for work on the main queue.
define_class!(
    #[unsafe(super = NSObject)]
    #[thread_kind = MainThreadOnly]
    #[ivars = Model]
    struct Delegate;

    unsafe impl NSObjectProtocol for Delegate {}

    unsafe impl NSApplicationDelegate for Delegate {
        #[unsafe(method(applicationDidFinishLaunching:))]
        fn launched(&self, _: &NSNotification) {
            let login = login_launch();
            self.load();
            unsafe {
                NSWorkspace::sharedWorkspace().notificationCenter().addObserver_selector_name_object(
                    self, sel!(didWake:), Some(NSWorkspaceDidWakeNotification), None,
                );
            }
            self.sync_menu();
            if login { self.configure(); } else { self.show(); }
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn reopen(&self, _: &NSApplication, _: bool) -> bool {
            self.show();
            false
        }

        #[unsafe(method(applicationDidBecomeActive:))]
        fn active(&self, _: &NSNotification) {
            if self.ivars().panel.borrow().is_some() {
                self.configure();
            }
        }

        #[unsafe(method(applicationWillTerminate:))]
        fn terminating(&self, _: &NSNotification) {
            self.stop_sample();
            self.ivars().worker.take();
            unsafe { NSWorkspace::sharedWorkspace().notificationCenter().removeObserver(self) }
        }
    }

    unsafe impl NSWindowDelegate for Delegate {
        #[unsafe(method(windowWillClose:))]
        fn closed(&self, _: &NSNotification) {
            self.stop_sample();
            // Keep the window alive through AppKit's close notification.
            if let Some(panel) = self.ivars().panel.take() {
                panel.window.setDelegate(None);
                let _ = Retained::autorelease_ptr(panel.window);
            }
        }
    }

    impl Delegate {
        #[unsafe(method(didWake:))]
        fn wake(&self, _: &NSNotification) {
            self.stop_sample();
            self.ivars().worker.take();
            self.configure();
        }

        #[unsafe(method(showSettings:))]
        fn open(&self, _: &AnyObject) { self.show(); }

        #[unsafe(method(quit:))]
        fn quit(&self, _: &AnyObject) {
            NSApplication::sharedApplication(self.mtm()).terminate(None);
        }

        #[unsafe(method(toggle:))]
        fn toggle(&self, _: &AnyObject) {
            let model = self.ivars();
            if model.state.get() == State::Permission && !input::trusted() {
                self.show();
                request_access();
                return;
            }
            model.paused.set(model.state.get() == State::Running);
            self.stop_sample();
            self.configure();
        }

        #[unsafe(method(changed:))]
        fn changed(&self, sender: &AnyObject) {
            let model = self.ivars();
            let mut prefs = model.prefs.get();
            let store = NSUserDefaults::standardUserDefaults();
            if let Some(slider) = sender.downcast_ref::<NSSlider>() {
                let value = Settings::valid_lines(slider.integerValue());
                if prefs.lines == value { return; }
                prefs.lines = value;
                store.setInteger_forKey(value as isize, ns_string!("lines"));
                // Distance cannot change the tap mask, permissions or login state.
                model.prefs.set(prefs);
                if let Some(worker) = model.worker.borrow().as_ref() {
                    worker.scroll().update(prefs);
                }
                if let Some(panel) = model.panel.borrow().as_ref() {
                    panel.show_lines(value);
                }
                return;
            } else if let Some(switch) = sender.downcast_ref::<NSSwitch>() {
                let on = switch.state() == 1;
                let key = match switch.tag() {
                    0 => { prefs.reverse = on; ns_string!("reverse") }
                    1 => { prefs.fixed = on; ns_string!("fixed") }
                    2 => { prefs.gestures = on; ns_string!("gestures") }
                    3 => { self.change_login(on); return; }
                    4 => {
                        model.show_menu.set(on);
                        self.sync_menu();
                        ns_string!("showMenuBarIcon")
                    }
                    _ => return,
                };
                store.setBool_forKey(on, key);
            }
            model.prefs.set(prefs);
            self.configure();
        }

        #[unsafe(method(selectTab:))]
        fn select_tab(&self, sender: &NSSegmentedControl) {
            self.stop_sample();
            if let Some(panel) = self.ivars().panel.borrow().as_ref() {
                panel.select(self, sender.selectedSegment() == 1);
            }
        }

        #[unsafe(method(sample:))]
        fn sample(&self, _: &AnyObject) {
            let model = self.ivars();
            if model.timer.borrow().is_some() {
                self.stop_sample();
                return;
            }
            if let (Some(worker), Some(panel)) = (model.worker.borrow().as_ref(), model.panel.borrow().as_ref()) {
                worker.scroll().start_sample();
                panel.sampling();
                let timer = unsafe {
                    NSTimer::scheduledTimerWithTimeInterval_target_selector_userInfo_repeats(
                        15., self, sel!(endSample:), None, false,
                    )
                };
                model.timer.replace(Some(timer));
            }
        }

        #[unsafe(method(endSample:))]
        fn end_sample(&self, _: &NSTimer) { self.stop_sample(); }
    }
);

impl Delegate {
    fn load(&self) {
        let store = NSUserDefaults::standardUserDefaults();
        let flag = |key: &NSString| store.objectForKey(key).is_none() || store.boolForKey(key);
        self.ivars().prefs.set(Settings {
            reverse: flag(ns_string!("reverse")),
            fixed: flag(ns_string!("fixed")),
            gestures: flag(ns_string!("gestures")),
            lines: Settings::valid_lines(store.integerForKey(ns_string!("lines"))),
        });
        self.ivars()
            .show_menu
            .set(flag(ns_string!("showMenuBarIcon")));
    }

    fn show(&self) {
        let model = self.ivars();
        if model.panel.borrow().is_none() {
            model.panel.replace(Some(Panel::new(self)));
        }
        self.configure();
        let window = model.panel.borrow().as_ref().unwrap().window.clone();
        window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        NSApplication::sharedApplication(self.mtm()).activateIgnoringOtherApps(true);
    }

    fn configure(&self) {
        let model = self.ivars();
        let prefs = model.prefs.get();
        let mask = input::mask(prefs);
        let state = if mask == 0 {
            model.paused.set(false);
            State::Inactive
        } else if model.paused.get() {
            State::Paused
        } else if !input::trusted() {
            State::Permission
        } else {
            State::Running
        };
        if state != State::Running
            || model
                .worker
                .borrow()
                .as_ref()
                .is_some_and(|w| w.mask != mask || w.has_stopped())
        {
            self.stop_sample();
            model.worker.take();
        }
        model.state.set(state);
        if state == State::Running {
            let mut worker = model.worker.borrow_mut();
            if let Some(w) = worker.as_ref() {
                w.scroll().update(prefs);
            } else {
                *worker = Worker::start(prefs);
                if worker.is_none() {
                    model.state.set(State::Failed);
                }
            }
        }
        self.refresh("");
    }

    fn refresh(&self, note: &str) {
        let model = self.ivars();
        let state = model.state.get();
        if let Some(panel) = model.panel.borrow().as_ref() {
            let status = unsafe { SMAppService::mainAppService().status() };
            let login = status == SMAppServiceStatus::Enabled;
            let note = if note.is_empty() && status == SMAppServiceStatus::RequiresApproval {
                "请在「通用 → 登录项」中允许 WheelKit。"
            } else {
                note
            };
            panel.sync(model.prefs.get(), login, model.show_menu.get(), state, note);
        }
        if let Some(menu) = model.menu.borrow().as_ref() {
            menu.toggle.setTitle(&NSString::from_str(state.button()));
            menu.toggle.setEnabled(state != State::Inactive);
            if let Some(button) = menu.status.button(self.mtm()) {
                button.setToolTip(Some(&NSString::from_str(&format!(
                    "WheelKit · {}",
                    state.label()
                ))));
                button.setAppearsDisabled(state != State::Running);
            }
        }
    }

    fn change_login(&self, enable: bool) {
        // SMAppService is available on the minimum supported system (macOS 13).
        let service = unsafe { SMAppService::mainAppService() };
        let result = unsafe {
            if enable && service.status() == SMAppServiceStatus::RequiresApproval {
                SMAppService::openSystemSettingsLoginItems();
                Ok(())
            } else if enable {
                service.registerAndReturnError()
            } else {
                service.unregisterAndReturnError()
            }
        };
        match result {
            Ok(()) => self.refresh(""),
            Err(e) => self.refresh(&format!("登录项设置失败，{}", e.localizedDescription())),
        }
    }

    fn sync_menu(&self) {
        let model = self.ivars();
        if !model.show_menu.get() {
            if let Some(menu) = model.menu.take() {
                NSStatusBar::systemStatusBar().removeStatusItem(&menu.status);
            }
            return;
        }
        if model.menu.borrow().is_some() {
            return;
        }
        let mtm = self.mtm();
        let status = NSStatusBar::systemStatusBar().statusItemWithLength(-1.);
        if let Some(button) = status.button(mtm) {
            if let Some(icon) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                ns_string!("computermouse"),
                Some(ns_string!("WheelKit")),
            ) {
                button.setImage(Some(&icon));
            } else {
                button.setTitle(ns_string!("WK"));
            }
        }
        let menu = NSMenu::new(mtm);
        menu.setAutoenablesItems(false);
        let item = |title: &NSString, selector, key: &NSString| unsafe {
            let item = menu.addItemWithTitle_action_keyEquivalent(title, Some(selector), key);
            item.setTarget(Some(self));
            item
        };
        item(
            ns_string!("WheelKit 设置…"),
            sel!(showSettings:),
            ns_string!(","),
        );
        let toggle = item(ns_string!("暂停"), sel!(toggle:), ns_string!(""));
        menu.addItem(&NSMenuItem::separatorItem(mtm));
        item(ns_string!("退出 WheelKit"), sel!(quit:), ns_string!("q"));
        status.setMenu(Some(&menu));
        model.menu.replace(Some(Menu { status, toggle }));
    }

    fn stop_sample(&self) {
        let model = self.ivars();
        if let Some(timer) = model.timer.take() {
            timer.invalidate();
            if let Some(worker) = model.worker.borrow().as_ref() {
                let result = worker.scroll().stop_sample();
                if let Some(panel) = model.panel.borrow().as_ref() {
                    panel.results(result);
                }
            }
        }
    }
}

fn login_launch() -> bool {
    // kAEOpenApplication, keyAEPropData, keyAELaunchedAsLogInItem.
    NSAppleEventManager::sharedAppleEventManager()
        .currentAppleEvent()
        .filter(|e| e.eventID() == u32::from_be_bytes(*b"oapp"))
        .and_then(|e| e.paramDescriptorForKeyword(u32::from_be_bytes(*b"prdt")))
        .is_some_and(|d| d.enumCodeValue() == u32::from_be_bytes(*b"lgit"))
}

fn request_access() {
    unsafe extern "C" {
        static kAXTrustedCheckOptionPrompt: &'static NSString;
        fn AXIsProcessTrustedWithOptions(options: &NSDictionary<NSString, NSNumber>) -> bool;
    }
    // CFString/CFDictionary are toll-free bridged to their Foundation types.
    unsafe {
        let options = NSDictionary::from_slices(
            &[kAXTrustedCheckOptionPrompt],
            &[&*NSNumber::numberWithBool(true)],
        );
        AXIsProcessTrustedWithOptions(&options);
    }
    if let Some(url) = NSURL::URLWithString(ns_string!(
        "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"
    )) {
        NSWorkspace::sharedWorkspace().openURL(&url);
    }
}

pub fn run() {
    let mtm = MainThreadMarker::new().expect("AppKit must start on the main thread");
    let (app, delegate) = autoreleasepool(|_| {
        let app = NSApplication::sharedApplication(mtm);
        let this = Delegate::alloc(mtm).set_ivars(Model::default());
        let delegate: Retained<Delegate> = unsafe { msg_send![super(this), init] };
        app.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));
        (app, delegate)
    });
    app.run();
    drop(delegate);
}
