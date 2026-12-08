//! Process-wide tokio runtime shared by all blocking FFI calls.

use std::sync::OnceLock;

use tokio::runtime::{Builder, Runtime};

pub fn runtime() -> &'static Runtime {
    static RT: OnceLock<Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        Builder::new_multi_thread()
            .enable_all()
            .thread_name("openjiuwen-py")
            .build()
            .expect("failed to build the openjiuwen-py tokio runtime")
    })
}
