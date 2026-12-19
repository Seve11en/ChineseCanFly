fn main() {
    println!("cargo:rerun-if-changed=assets/superman.ico");
    let mut res = winres::WindowsResource::new();
    res.set_icon("assets/superman.ico");
    if std::env::var("CARGO_FEATURE_AMD_EDITION").is_ok() {
        res.set("ProductName", "中国人能飞 A卡专享版");
        res.set("FileDescription", "中国人能飞 · AMD Radeon A卡专享启动器 v1.0.3");
    } else {
        res.set("ProductName", "中国人能飞 启动器");
        res.set("FileDescription", "中国人能飞 · 全硬件自适应 GTA6 启动器 v1.0.3");
    }
    res.compile().expect("Failed to embed Windows icon resource");
}
