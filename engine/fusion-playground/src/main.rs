mod api;
mod dictionaries;
mod http;

use std::{
    env, fs, io,
    net::{Ipv4Addr, TcpListener},
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    thread,
    time::Duration,
};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    const USAGE: &str = "fusion-playground [--port PORT] [--memory-file PATH | --no-memory]";
    let mut args = env::args_os().skip(1);
    let mut port = 7878;
    let mut memory = None;
    while let Some(arg) = args.next() {
        match arg.to_str() {
            Some("--port") => {
                port = args
                    .next()
                    .and_then(|arg| arg.into_string().ok())
                    .ok_or(USAGE)?
                    .parse()?
            }
            Some("--memory-file") if memory.is_none() => {
                memory = Some(Some(PathBuf::from(
                    args.next().filter(|path| !path.is_empty()).ok_or(USAGE)?,
                )));
            }
            Some("--no-memory") if memory.is_none() => memory = Some(None),
            Some("--help" | "-h") => {
                println!(
                    "{USAGE}\nDefault port: 7878 (0: automatic).\nDefault memory: FUSION_IME_HOME/playground/memory.log."
                );
                return Ok(());
            }
            _ => return Err(USAGE.into()),
        }
    }

    let home = cache_home()?;
    let memory = memory.unwrap_or_else(|| Some(home.join("playground/memory.log")));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))?;
    let state = Arc::new(api::App::new(
        &home,
        listener.local_addr()?,
        memory.as_deref(),
    ));
    let active = Arc::new(AtomicUsize::new(0));
    if memory.is_some() {
        let state = Arc::clone(&state);
        let active = Arc::clone(&active);
        thread::spawn(move || {
            loop {
                thread::sleep(Duration::from_secs(1));
                if active.load(Ordering::Relaxed) == 0 {
                    state.maintain_memory();
                }
            }
        });
    }
    println!("http://{}/", listener.local_addr()?);
    for stream in listener.incoming() {
        let stream = stream?;
        if active.load(Ordering::Relaxed) >= 16 {
            continue;
        }
        active.fetch_add(1, Ordering::Relaxed);
        let state = Arc::clone(&state);
        let active = Arc::clone(&active);
        thread::spawn(move || {
            let _ = http::serve(stream, &state);
            active.fetch_sub(1, Ordering::Relaxed);
        });
    }
    Ok(())
}

fn cache_home() -> io::Result<PathBuf> {
    let home = env::var_os("FUSION_IME_HOME")
        .ok_or_else(|| io::Error::other("load scripts/env before starting the playground"))?;
    let home = fs::canonicalize(home)?;
    let workspace = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    if let Ok(workspace) = fs::canonicalize(workspace) {
        for folder in [&home, &home.join("feedback")] {
            let resolved = fs::canonicalize(folder).unwrap_or_else(|_| folder.clone());
            if resolved.starts_with(&workspace) {
                return Err(io::Error::other(
                    "FUSION_IME_HOME must be outside the workspace",
                ));
            }
        }
    }
    Ok(home)
}
