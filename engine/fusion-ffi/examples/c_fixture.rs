use std::{env, io, path::PathBuf};

#[path = "../tests/c/fixture.rs"]
mod fixture;

fn main() -> io::Result<()> {
    let directory = env::args_os().nth(1).ok_or_else(|| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "expected C test dictionary directory",
        )
    })?;
    let directory = PathBuf::from(directory);
    fixture::write(&directory)?;
    fusion_cli::DictionaryPack::write_fixtures(&directory.join("session")).map_err(io::Error::other)
}
