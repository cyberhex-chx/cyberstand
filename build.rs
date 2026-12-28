fn main() {
    println!("cargo:rerun-if-changed=windows/arquibancada.ico");
    #[cfg(windows)]
    winresource::WindowsResource::new().set_icon("windows/arquibancada.ico").compile().expect("ícone do programa");
}
