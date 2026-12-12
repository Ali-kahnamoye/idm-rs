fn main() {
    println!("cargo:rerun-if-changed=assets/idm-rs.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/idm-rs.ico");
        res.set("ProductName", "IDM-RS");
        res.set("FileDescription", "IDM-RS Download Manager");
        res.set("CompanyName", "IDM-RS");
        if let Err(e) = res.compile() {
            println!("cargo:warning=icon resource skipped: {}", e);
        }
    }
}
