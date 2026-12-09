#![cfg(any(test, windows))]

mod candidate_display;
mod guide;
mod key_input;
mod menu;
mod reading;
mod settings;
mod settings_form;
mod state;

#[cfg(windows)]
mod win;

#[cfg(windows)]
#[doc(hidden)]
pub use win::run_settings;
