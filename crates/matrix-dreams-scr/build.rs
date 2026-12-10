//! On Windows, the screensaver's resources: its name in the Screen Saver
//! Settings list (string 1; without it Windows shows the file's name) and
//! the file's version details.

fn main() {
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() != Ok("windows") {
        return;
    }
    let mut res = winresource::WindowsResource::new();
    res.set("ProductName", "Matrix Dreams")
        .set(
            "FileDescription",
            "Matrix Dreams screensaver (an unofficial fan project)",
        )
        .set("OriginalFilename", "MatrixDreams.scr")
        .set(
            "LegalCopyright",
            "Copyright (c) 2026 kay-dutch, MIT License",
        )
        .append_rc_content("STRINGTABLE\nBEGIN\n    1 \"Matrix Dreams\"\nEND\n");
    if let Err(e) = res.compile() {
        // A build without them still runs; Windows lists it by file name.
        println!("cargo::warning=Windows resources not embedded: {e}");
    }
}
