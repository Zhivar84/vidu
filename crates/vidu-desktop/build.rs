fn main() {
    println!("cargo:rerun-if-changed=../../assets/icons/icon.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new()
        .set_icon("../../assets/icons/icon.ico")
        .set("ProductName", "Vidu")
        .set("FileDescription", "Vidu")
        .compile()
        .expect("compile Vidu icon resource");
}
