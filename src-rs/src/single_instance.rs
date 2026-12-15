use std::{
    hash::{DefaultHasher, Hash, Hasher},
    io,
    path::Path,
};

use async_channel::Sender;
use interprocess::local_socket::{
    prelude::*,
    tokio::{prelude::*, Stream},
    GenericFilePath, GenericNamespaced, ListenerOptions,
};

use crate::tray::TrayAction;

pub fn start(
    runtime: &tokio::runtime::Runtime,
    data_dir: &Path,
    background: bool,
    actions: Sender<TrayAction>,
) -> io::Result<bool> {
    let mut hasher = DefaultHasher::new();
    data_dir.hash(&mut hasher);
    let name = format!("radianite-{:016x}", hasher.finish());
    let name = if GenericNamespaced::is_supported() {
        name.to_ns_name::<GenericNamespaced>()?
    } else {
        std::fs::create_dir_all(data_dir)?;
        data_dir
            .join("instance.sock")
            .to_fs_name::<GenericFilePath>()?
    };
    let listener = {
        let _runtime = runtime.enter();
        ListenerOptions::new().name(name.borrow()).create_tokio()
    };
    match listener {
        Ok(listener) => {
            runtime.spawn(async move {
                while let Ok(_stream) = listener.accept().await {
                    if actions.send(TrayAction::Show).await.is_err() {
                        break;
                    }
                }
            });
            Ok(true)
        }
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => {
            if !background {
                runtime.block_on(Stream::connect(name))?;
            }
            Ok(false)
        }
        Err(error) => Err(error),
    }
}
