//! Routes `playhead://` URLs opened by the OS (such as `playhead://soundcloud/callback?...`)
//! from `application.on_open_urls` into the running `IntegrationsStore`.

use std::sync::{Mutex, OnceLock};

use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};

struct Channel {
    tx: UnboundedSender<String>,
    rx: Mutex<Option<UnboundedReceiver<String>>>,
}

fn channel() -> &'static Channel {
    static CHANNEL: OnceLock<Channel> = OnceLock::new();
    CHANNEL.get_or_init(|| {
        let (tx, rx) = unbounded();
        Channel {
            tx,
            rx: Mutex::new(Some(rx)),
        }
    })
}

/// Called from `application.on_open_urls` on macOS/Windows/Linux.
pub fn push_urls(urls: Vec<String>) {
    let tx = &channel().tx;
    for url in urls {
        let _ = tx.unbounded_send(url);
    }
}

/// Claims the receiver once the main window and `IntegrationsStore` are initialized.
pub fn take_receiver() -> Option<UnboundedReceiver<String>> {
    channel().rx.lock().ok()?.take()
}
