fn main() {
    #[cfg(target_os = "windows")]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/screencraft.ico");
        if let Err(err) = res.compile() {
            println!("cargo:warning=Icon-Ressource konnte nicht eingebettet werden: {err}");
        }
    }
}
