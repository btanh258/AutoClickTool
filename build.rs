fn main() {
    println!("cargo:rerun-if-changed=icon_AutoClickTool.ico");
    winresource::WindowsResource::new()
        .set_icon("icon_AutoClickTool.ico")
        .set("ProductName", "AutoClickTool")
        .compile()
        .expect("could not embed Windows resources");
}
