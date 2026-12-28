fn main() {
    println!("cargo:rerun-if-changed=assets/RustApps.ico");
    let mut res = winresource::WindowsResource::new();
    res.set_icon("assets/RustApps.ico")
        .set("ProductName", "RustApps")
        .set("FileDescription", "RustApps • Bibliothèque Windows")
        .set("CompanyName", "RustApps");
    res.compile().expect("Ressources Windows");
}
