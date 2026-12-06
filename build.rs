fn main() {
    #[cfg(target_os = "windows")]
    {
        println!("cargo:rerun-if-changed=assets/screencraft.ico");
        println!("cargo:rerun-if-changed=assets/screencraft.manifest");

        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/screencraft.ico");
        res.set_manifest_file("assets/screencraft.manifest");
        res.set("ProductName", "Screencraft");
        res.set(
            "FileDescription",
            "Screencraft - Open-Source Screen Recorder (HEVC/H.265 & AV1)",
        );
        res.set("CompanyName", "lukashold (Open Source)");
        res.set("LegalCopyright", "Copyright (c) 2026 lukashold (MIT License)");
        res.set("OriginalFilename", "screencraft.exe");
        res.set("InternalName", "screencraft");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Windows-Ressource konnte nicht eingebettet werden: {err}");
        }
    }
}
