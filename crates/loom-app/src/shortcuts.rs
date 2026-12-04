use relm4::gtk::glib;
use relm4::gtk::prelude::*;
use relm4::{gtk, ComponentSender};

use crate::app::{App, AppMsg};

/// Registers global keyboard shortcuts on the main application window.
pub fn install_window_shortcuts(window: &impl IsA<gtk::Widget>, sender: &ComponentSender<App>) {
    let controller = gtk::ShortcutController::new();
    controller.set_scope(gtk::ShortcutScope::Managed);
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);

    let bindings: &[(&str, AppMsg)] = &[
        ("<Control>o", AppMsg::RequestOpenVaultDialog),
        ("<Control>s", AppMsg::SaveNow),
        ("<Control><Shift>s", AppMsg::TakeSnapshot(None)),
        ("<Control><Shift>c", AppMsg::ToggleCorkboard),
        ("<Control><Shift>e", AppMsg::OpenCompilerDialog),
        ("<Control>k", AppMsg::ToggleQuickSwitcher),
        ("<Control>p", AppMsg::ToggleQuickSwitcher),
        ("<Control>m", AppMsg::ToggleLivePreview),
        ("<Control><Shift>r", AppMsg::ToggleReaderMode),
        ("<Control><Shift>backslash", AppMsg::ToggleSplitView),
        ("<Control><Shift>d", AppMsg::ToggleDistractionFree),
        ("F11", AppMsg::ToggleDistractionFree),
        ("F2", AppMsg::RequestRenameChapter),
        ("<Control><Shift>f", AppMsg::ToggleFocusMode),
        ("<Control><Shift>t", AppMsg::ToggleTypewriterMode),
        ("<Control>backslash", AppMsg::ToggleBinder),
        ("<Control><Alt>i", AppMsg::ToggleInspector),
    ];

    for (trigger_str, message) in bindings {
        if let Some(trigger) = gtk::ShortcutTrigger::parse_string(trigger_str) {
            let tx = sender.input_sender().clone();
            let msg_template = message.clone();
            let action = gtk::CallbackAction::new(move |_, _| {
                let _ = tx.send(msg_template.clone());
                glib::Propagation::Stop
            });
            let shortcut = gtk::Shortcut::new(Some(trigger), Some(action));
            controller.add_shortcut(shortcut);
        }
    }

    window.add_controller(controller);

    // Bubble-phase Escape shortcut to exit pure Zen Mode cleanly without interfering with popovers
    let esc_controller = gtk::ShortcutController::new();
    esc_controller.set_scope(gtk::ShortcutScope::Managed);
    esc_controller.set_propagation_phase(gtk::PropagationPhase::Bubble);
    if let Some(esc_trigger) = gtk::ShortcutTrigger::parse_string("Escape") {
        let tx = sender.input_sender().clone();
        let esc_action = gtk::CallbackAction::new(move |_, _| {
            let _ = tx.send(AppMsg::ExitZenMode);
            glib::Propagation::Proceed
        });
        esc_controller.add_shortcut(gtk::Shortcut::new(Some(esc_trigger), Some(esc_action)));
    }
    window.add_controller(esc_controller);
}
