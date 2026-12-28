fn main() {
    println!("cargo:rerun-if-changed=windows/cyberstand.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("windows/cyberstand.ico").compile().expect("ícone do programa");
}
