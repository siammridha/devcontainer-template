use std::cell::RefCell;
use std::path::PathBuf;

use objc2::rc::Retained;
use objc2::runtime::{AnyObject, NSObject, NSObjectProtocol, ProtocolObject};
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
use objc2_app_kit::{
    NSAccessibility, NSBackingStoreType, NSButton, NSControl, NSControlStateValueOff,
    NSControlStateValueOn, NSFont, NSLayoutConstraint, NSLayoutConstraintOrientation, NSScrollView,
    NSSecureTextField, NSTextField, NSTextFieldBezelStyle, NSTitlebarSeparatorStyle, NSWindow,
    NSWindowDelegate, NSWindowStyleMask,
};
use objc2_foundation::{NSNotification, NSPoint, NSRect, NSSize, NSString, ns_string};

use lookout::certificate;
use lookout::variables::{self, Value, Variable};

use super::style::{
    ButtonStyle, DIM, FlatButton, GlassButtonSpec, INK, Kind, Panel, RED, Rgba, WIN, add, at_most,
    eq, fill_width, glass_text_button, height_of, hex, line, panel, shrinks, text,
};

const ROW_HEIGHT: f64 = 40.0;
const ABOUT: &str = "Use one in devcontainer.json as ${localEnv:NAME}. They are for every project. Mark one Secret to hide its value and keep it in the macOS Keychain. After a change, open a new terminal for remoteEnv, or rebuild the container for containerEnv.";
const ABOUT_CERTIFICATE: &str = "Lookout installs this file in every container when it starts, so programs there trust your proxy. After a change, stop and start the container.";

pub struct Ivars {
    window: Retained<NSWindow>,
    list: Retained<Panel>,
    list_end: RefCell<Option<Retained<NSLayoutConstraint>>>,
    name: Retained<NSTextField>,
    plain: Retained<NSTextField>,
    hidden: Retained<NSSecureTextField>,
    secret: Retained<NSButton>,
    error: Retained<NSTextField>,
    certificate: Retained<NSTextField>,
    certificate_remove: Retained<FlatButton>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[name = "LookoutSettingsWindow"]
    #[ivars = Ivars]
    pub struct SettingsWindow;

    unsafe impl NSObjectProtocol for SettingsWindow {}

    unsafe impl NSWindowDelegate for SettingsWindow {
        #[unsafe(method(windowWillClose:))]
        fn window_will_close(&self, _note: &NSNotification) {
            self.ivars().window.setDelegate(None);
            super::settings_window_closed();
        }
    }

    impl SettingsWindow {
        #[unsafe(method(addVariable:))]
        fn add_variable(&self, _sender: Option<&AnyObject>) {
            let ivars = self.ivars();
            let name = ivars.name.stringValue().to_string();
            let secret = self.is_secret();
            let value = self.value_field(secret).stringValue().to_string();
            let saved = variables::save(name.trim(), &value, secret);
            if saved.is_ok() {
                ivars.name.setStringValue(ns_string!(""));
                self.value_field(secret).setStringValue(ns_string!(""));
                ivars.secret.setState(NSControlStateValueOff);
                self.show_value_field();
                ivars.window.makeFirstResponder(Some(&ivars.name));
            }
            self.changed(saved);
        }

        #[unsafe(method(secretChanged:))]
        fn secret_changed(&self, _sender: Option<&AnyObject>) {
            let secret = self.is_secret();
            let (from, to) = (self.value_field(!secret), self.value_field(secret));
            to.setStringValue(&from.stringValue());
            from.setStringValue(ns_string!(""));
            self.show_value_field();
            self.ivars().window.makeFirstResponder(Some(to));
        }

        #[unsafe(method(chooseCertificate:))]
        fn choose_certificate(&self, _sender: Option<&AnyObject>) {
            let Some(file) = super::choose_file(self.mtm(), "Choose") else {
                return;
            };
            match certificate::read(&file) {
                Ok(_) => self.set_certificate(Some(file)),
                Err(e) => self.show_certificate(&e, RED),
            }
        }

        #[unsafe(method(removeCertificate:))]
        fn remove_certificate(&self, _sender: Option<&AnyObject>) {
            self.set_certificate(None);
        }

        #[unsafe(method(removeVariable:))]
        fn remove_variable(&self, sender: Option<&NSControl>) {
            let row = sender.and_then(|s| usize::try_from(s.tag()).ok());
            if let Some(variable) = row.and_then(|row| variables::list().into_iter().nth(row)) {
                let removed = variables::remove(&variable.name);
                // The clicked button lives in the list this rebuilds, so it must not be freed mid-action.
                super::later(move || super::settings_changed(removed));
            }
        }
    }
);

impl SettingsWindow {
    pub fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(520.0, 540.0));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                frame,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(ns_string!("Settings"));
        window.setTitlebarAppearsTransparent(true);
        window.setTitlebarSeparatorStyle(NSTitlebarSeparatorStyle::None);
        window.setBackgroundColor(Some(&hex(WIN)));
        let body = panel(mtm, Some(hex(WIN)), 0.0);
        window.setContentView(Some(&body));

        let heading = |words: &str| text(mtm, words, NSFont::boldSystemFontOfSize(15.0), INK);
        let note = |words: &str| {
            let note = NSTextField::wrappingLabelWithString(&NSString::from_str(words), mtm);
            note.setFont(Some(&NSFont::systemFontOfSize(12.0)));
            note.setTextColor(Some(&hex(DIM)));
            note
        };
        let title = heading("Environment variables");
        let about = note(ABOUT);
        add(&body, &title);
        eq(&title.topAnchor(), &body.topAnchor(), 14.0);
        eq(&title.leadingAnchor(), &body.leadingAnchor(), 18.0);
        add(&body, &about);
        eq(&about.topAnchor(), &title.bottomAnchor(), 4.0);
        eq(&about.leadingAnchor(), &title.leadingAnchor(), 0.0);
        eq(&body.trailingAnchor(), &about.trailingAnchor(), 18.0);

        let section = || {
            let section = panel(mtm, None, 0.0);
            add(&body, &section);
            fill_width(&section, &body);
            let border = line(mtm);
            add(&section, &border);
            fill_width(&border, &section);
            eq(&border.topAnchor(), &section.topAnchor(), 0.0);
            height_of(&border, 0.5);
            section
        };
        let footer = section();
        let proxy = section();
        eq(&footer.bottomAnchor(), &proxy.topAnchor(), 0.0);
        eq(&proxy.bottomAnchor(), &body.bottomAnchor(), 0.0);

        let scroll = NSScrollView::initWithFrame(NSScrollView::alloc(mtm), NSRect::ZERO);
        scroll.setDrawsBackground(false);
        scroll.setHasVerticalScroller(true);
        scroll.setAutohidesScrollers(true);
        add(&body, &scroll);
        eq(&scroll.topAnchor(), &about.bottomAnchor(), 10.0);
        eq(&scroll.bottomAnchor(), &footer.topAnchor(), 0.0);
        fill_width(&scroll, &body);
        let list = panel(mtm, None, 0.0);
        list.setTranslatesAutoresizingMaskIntoConstraints(false);
        scroll.setDocumentView(Some(&list));
        let clip = scroll.contentView();
        eq(&list.topAnchor(), &clip.topAnchor(), 0.0);
        fill_width(&list, &clip);

        let name = NSTextField::textFieldWithString(ns_string!(""), mtm);
        let plain = NSTextField::textFieldWithString(ns_string!(""), mtm);
        let hidden = NSSecureTextField::new(mtm);
        hidden.setHidden(true);
        for (field, label, id) in [
            (&*name, "Name", "settings.name"),
            (&*plain, "Value", "settings.value"),
            (&**hidden, "Value", "settings.value"),
        ] {
            field.setBezelStyle(NSTextFieldBezelStyle::RoundedBezel);
            field.setFont(Some(&NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0)));
            field.setPlaceholderString(Some(&NSString::from_str(label)));
            field.setAccessibilityLabel(Some(&NSString::from_str(label)));
            field.setAccessibilityIdentifier(Some(&NSString::from_str(id)));
            add(&footer, field);
        }
        unsafe {
            name.setNextKeyView(Some(&plain));
            plain.setNextKeyView(Some(&hidden));
        }
        let secret = unsafe {
            NSButton::checkboxWithTitle_target_action(
                ns_string!("Secret"),
                None,
                Some(sel!(secretChanged:)),
                mtm,
            )
        };
        secret.setAccessibilityIdentifier(Some(ns_string!("settings.secret")));
        add(&footer, &secret);
        unsafe {
            hidden.setNextKeyView(Some(&secret));
            secret.setNextKeyView(Some(&name));
        }
        let error = text(mtm, "", NSFont::systemFontOfSize(12.0), RED);
        shrinks(&error);
        add(&footer, &error);

        let proxy_title = heading("Proxy certificate");
        let proxy_about = note(ABOUT_CERTIFICATE);
        let certificate = text(
            mtm,
            "",
            NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0),
            DIM,
        );
        shrinks(&certificate);
        let certificate_remove = FlatButton::new(
            mtm,
            Kind::Icon("trash"),
            "Remove the proxy certificate",
            sel!(removeCertificate:),
            0,
            None,
        );
        certificate_remove
            .setAccessibilityIdentifier(Some(ns_string!("settings.certificate.remove")));

        let this = Self::alloc(mtm).set_ivars(Ivars {
            window,
            list,
            list_end: RefCell::new(None),
            name: name.clone(),
            plain: plain.clone(),
            hidden: hidden.clone(),
            secret: secret.clone(),
            error: error.clone(),
            certificate: certificate.clone(),
            certificate_remove: certificate_remove.clone(),
        });
        let this: Retained<Self> = unsafe { msg_send![super(this), init] };
        unsafe {
            secret.setTarget(Some(&this));
            certificate_remove.setTarget(Some(&this));
        }
        let save = glass_text_button(
            mtm,
            GlassButtonSpec {
                title: Some("Add"),
                icon: None,
                style: ButtonStyle::Plain,
                id: "settings.add",
                label: "Add",
            },
            sel!(addVariable:),
            0,
            Some(&this),
            36.0,
        );
        save.setKeyEquivalent(ns_string!("\r"));
        add(&footer, &save);
        eq(&save.topAnchor(), &footer.topAnchor(), 10.0);
        eq(&footer.trailingAnchor(), &save.trailingAnchor(), 16.0);
        eq(&name.leadingAnchor(), &footer.leadingAnchor(), 18.0);
        eq(&plain.leadingAnchor(), &name.trailingAnchor(), 8.0);
        eq(&secret.leadingAnchor(), &plain.trailingAnchor(), 10.0);
        eq(&save.leadingAnchor(), &secret.trailingAnchor(), 10.0);
        eq(&plain.widthAnchor(), &name.widthAnchor(), 0.0);
        eq(&hidden.leadingAnchor(), &plain.leadingAnchor(), 0.0);
        eq(&hidden.trailingAnchor(), &plain.trailingAnchor(), 0.0);
        for control in [&**name, &**plain, &***hidden, &**secret] {
            eq(&control.centerYAnchor(), &save.centerYAnchor(), 0.0);
        }
        eq(&error.topAnchor(), &save.bottomAnchor(), 6.0);
        eq(&error.leadingAnchor(), &name.leadingAnchor(), 0.0);
        at_most(&error.trailingAnchor(), &footer.trailingAnchor(), -18.0);
        eq(&footer.bottomAnchor(), &error.bottomAnchor(), 10.0);

        let choose = glass_text_button(
            mtm,
            GlassButtonSpec {
                title: Some("Choose…"),
                icon: None,
                style: ButtonStyle::Plain,
                id: "settings.certificate.choose",
                label: "Choose the proxy certificate",
            },
            sel!(chooseCertificate:),
            0,
            Some(&this),
            36.0,
        );
        for view in [
            &**proxy_title,
            &**proxy_about,
            &**certificate,
            &**certificate_remove,
            &**choose,
        ] {
            add(&proxy, view);
        }
        eq(&proxy_title.topAnchor(), &proxy.topAnchor(), 12.0);
        eq(&proxy_title.leadingAnchor(), &proxy.leadingAnchor(), 18.0);
        eq(&proxy_about.topAnchor(), &proxy_title.bottomAnchor(), 4.0);
        eq(
            &proxy_about.leadingAnchor(),
            &proxy_title.leadingAnchor(),
            0.0,
        );
        eq(&proxy.trailingAnchor(), &proxy_about.trailingAnchor(), 18.0);
        eq(&choose.topAnchor(), &proxy_about.bottomAnchor(), 8.0);
        eq(&proxy.trailingAnchor(), &choose.trailingAnchor(), 16.0);
        eq(&proxy.bottomAnchor(), &choose.bottomAnchor(), 12.0);
        eq(
            &choose.leadingAnchor(),
            &certificate_remove.trailingAnchor(),
            10.0,
        );
        eq(
            &certificate.leadingAnchor(),
            &proxy_title.leadingAnchor(),
            0.0,
        );
        at_most(
            &certificate.trailingAnchor(),
            &certificate_remove.leadingAnchor(),
            -10.0,
        );
        for view in [&**certificate, &**certificate_remove] {
            eq(&view.centerYAnchor(), &choose.centerYAnchor(), 0.0);
        }

        let ivars = this.ivars();
        ivars
            .window
            .setDelegate(Some(ProtocolObject::from_ref(&*this)));
        ivars.window.setContentMinSize(NSSize::new(420.0, 380.0));
        ivars.window.center();
        this.reload();
        this.reload_certificate();
        this
    }

    pub fn show(&self) {
        let ivars = self.ivars();
        ivars.window.deminiaturize(None);
        ivars.window.makeKeyAndOrderFront(None);
        ivars.window.makeFirstResponder(Some(&ivars.name));
    }

    fn set_certificate(&self, file: Option<PathBuf>) {
        certificate::set(file);
        super::save_certificate();
        self.reload_certificate();
    }

    fn reload_certificate(&self) {
        let file = certificate::file();
        self.ivars().certificate_remove.setHidden(file.is_none());
        match file.map(|f| (certificate::read(&f), f)) {
            None => self.show_certificate("None", DIM),
            Some((Ok(_), file)) => self.show_certificate(&file.to_string_lossy(), INK),
            Some((Err(e), _)) => self.show_certificate(&e, RED),
        }
    }

    fn show_certificate(&self, words: &str, color: impl Into<Rgba>) {
        let label = &self.ivars().certificate;
        let words = NSString::from_str(words);
        label.setStringValue(&words);
        label.setTextColor(Some(&hex(color)));
        label.setToolTip(Some(&words));
    }

    fn is_secret(&self) -> bool {
        self.ivars().secret.state() == NSControlStateValueOn
    }

    fn value_field(&self, secret: bool) -> &NSTextField {
        let ivars = self.ivars();
        if secret { &ivars.hidden } else { &ivars.plain }
    }

    fn show_value_field(&self) {
        let secret = self.is_secret();
        self.value_field(!secret).setHidden(true);
        self.value_field(secret).setHidden(false);
    }

    pub fn changed(&self, result: Result<(), String>) {
        let error = result.err().unwrap_or_default();
        let label = &self.ivars().error;
        let shown = NSString::from_str(&error);
        label.setStringValue(&shown);
        label.setToolTip((!error.is_empty()).then_some(&*shown));
        if error.is_empty() {
            super::save_variables();
            self.reload();
        }
    }

    fn reload(&self) {
        let list = &self.ivars().list;
        for old in list.subviews().iter() {
            old.removeFromSuperview();
        }
        // The end constraint sits on the list itself, so removing the rows does not drop it.
        if let Some(old) = self.ivars().list_end.take() {
            old.setActive(false);
        }
        let mut bottom = list.topAnchor();
        for (i, variable) in variables::list().iter().enumerate() {
            let row = self.row(variable, i);
            add(list, &row);
            eq(&row.topAnchor(), &bottom, 0.0);
            eq(&row.leadingAnchor(), &list.leadingAnchor(), 18.0);
            eq(&list.trailingAnchor(), &row.trailingAnchor(), 16.0);
            height_of(&row, ROW_HEIGHT);
            bottom = row.bottomAnchor();
        }
        let end = list.bottomAnchor().constraintEqualToAnchor(&bottom);
        end.setActive(true);
        self.ivars().list_end.replace(Some(end));
    }

    fn row(&self, variable: &Variable, index: usize) -> Retained<Panel> {
        let mtm = self.mtm();
        let row = panel(mtm, None, 0.0);
        let mono = || NSFont::monospacedSystemFontOfSize_weight(12.0, 0.0);
        let name = text(mtm, &variable.name, mono(), INK);
        shrinks(&name);
        let value = match &variable.value {
            Value::Plain(value) => {
                let label = text(mtm, value, mono(), DIM);
                shrinks(&label);
                label.setMaximumNumberOfLines(1);
                label.setToolTip(Some(&NSString::from_str(value)));
                // Above the 250 from `shrinks`, so a long value is cut before the name is.
                name.setContentCompressionResistancePriority_forOrientation(
                    251.0,
                    NSLayoutConstraintOrientation::Horizontal,
                );
                label
            }
            Value::Secret(Some(_)) => text(mtm, "••••••••", mono(), DIM),
            Value::Secret(None) => text(mtm, "Not in the Keychain. Add it again.", mono(), RED),
        };
        let remove = FlatButton::new(
            mtm,
            Kind::Icon("trash"),
            &format!("Remove {}", variable.name),
            sel!(removeVariable:),
            index,
            Some(self),
        );
        remove.setAccessibilityIdentifier(Some(&NSString::from_str(&format!(
            "settings.remove.{}",
            variable.name
        ))));
        add(&row, &name);
        add(&row, &value);
        add(&row, &remove);
        eq(&name.leadingAnchor(), &row.leadingAnchor(), 0.0);
        at_most(&name.trailingAnchor(), &value.leadingAnchor(), -10.0);
        eq(&remove.leadingAnchor(), &value.trailingAnchor(), 10.0);
        eq(&row.trailingAnchor(), &remove.trailingAnchor(), 0.0);
        eq(&name.centerYAnchor(), &row.centerYAnchor(), 0.0);
        eq(&value.centerYAnchor(), &row.centerYAnchor(), 0.0);
        eq(&remove.centerYAnchor(), &row.centerYAnchor(), 0.0);
        row
    }
}
