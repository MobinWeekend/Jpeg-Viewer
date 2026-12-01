//! Debug-build-only capture for the application's existing console diagnostics.
//!
//! These macros preserve stdout/stderr output while forwarding messages to the
//! in-app Debug window only while it is open and monitoring is enabled.
//! They are not compiled into release builds. When capture is inactive, the
//! original formatting arguments go directly to the standard macros without
//! an intermediate String allocation.

macro_rules! println {
    () => {{
        if $crate::app::ui::debug_window::capture_enabled() {
            $crate::app::ui::debug_window::record_external_log(
                $crate::app::ui::debug_window::LogLevel::Info,
                concat!(module_path!(), " (", file!(), ":", line!(), ")"),
                String::new(),
            );
        }
        ::std::println!();
    }};
    ($($arg:tt)*) => {{
        if $crate::app::ui::debug_window::capture_enabled() {
            let message = format!($($arg)*);
            ::std::println!("{}", message);
            $crate::app::ui::debug_window::record_external_log(
                $crate::app::ui::debug_window::LogLevel::Info,
                concat!(module_path!(), " (", file!(), ":", line!(), ")"),
                message,
            );
        } else {
            ::std::println!($($arg)*);
        }
    }};
}

macro_rules! eprintln {
    () => {{
        if $crate::app::ui::debug_window::capture_enabled() {
            $crate::app::ui::debug_window::record_external_log(
                $crate::app::ui::debug_window::LogLevel::Error,
                concat!(module_path!(), " (", file!(), ":", line!(), ")"),
                String::new(),
            );
        }
        ::std::eprintln!();
    }};
    ($($arg:tt)*) => {{
        if $crate::app::ui::debug_window::capture_enabled() {
            let message = format!($($arg)*);
            ::std::eprintln!("{}", message);
            $crate::app::ui::debug_window::record_external_log(
                $crate::app::ui::debug_window::LogLevel::Error,
                concat!(module_path!(), " (", file!(), ":", line!(), ")"),
                message,
            );
        } else {
            ::std::eprintln!($($arg)*);
        }
    }};
}
