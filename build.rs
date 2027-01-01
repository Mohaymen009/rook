fn main() {
    println!("cargo:rerun-if-changed=brand/rook.ico");
    winresource::WindowsResource::new().set_icon("brand/rook.ico").set("ProductName", "Rook").set("FileDescription", "Rook").set("CompanyName", "Rook contributors").set("LegalCopyright", "Rook contributors. GPL-3.0").compile().unwrap();
}
