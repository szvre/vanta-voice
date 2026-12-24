fn main() {
    println!("cargo:rerun-if-changed=../installer/icon.ico");
    println!("cargo:rerun-if-changed=../ui/dist");
    println!("cargo:rerun-if-env-changed=VANTA_VOICE_UPDATE_URL");
    let mut r = winresource::WindowsResource::new();
    if std::path::Path::new("../installer/icon.ico").exists() {
        r.set_icon("../installer/icon.ico");
    }
    r.set("ProductName", "Vanta Voice").set("FileDescription", "Vanta Voice").set("LegalCopyright", "Vanta").set("OriginalFilename", "Vanta Voice.exe");
    if let Err(e) = r.compile() {
        println!("cargo:warning=no icon or version details: {e}");
    }
}
