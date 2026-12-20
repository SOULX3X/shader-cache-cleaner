mod icon;

fn main() {
    println!("cargo:rerun-if-changed=icon.rs");
    println!("cargo:rerun-if-changed=app.manifest");
    let out = std::path::PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    let ico = out.join("ShaderCacheCleaner.ico");
    std::fs::write(&ico, icon::ico()).unwrap();
    std::fs::write(out.join("icon.rgba"), icon::pixels(64)).unwrap();
    winresource::WindowsResource::new()
        .set_icon(ico.to_str().unwrap())
        .set_manifest_file("app.manifest")
        .set("ProductName", "Shader Cache Cleaner")
        .set("FileDescription", "Shader Cache Cleaner")
        .set("OriginalFilename", "shader-cache-cleaner.exe")
        .compile()
        .expect("Windows SDK resource compiler required");
}
