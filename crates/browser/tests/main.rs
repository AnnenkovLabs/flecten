//! The browsers of the chats with the real helper and the Chrome of this machine. Each test skips
//! itself where no Chrome is installed.

mod camoufox;
mod common;
mod extensions;
mod guard;
mod logins;
mod pages;
mod passkeys;
#[cfg(unix)]
mod processes;
mod profiles;
mod tools;
