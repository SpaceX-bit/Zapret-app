// Вшивает иконку app.ico и сведения о программе в zapret-app.exe (только для Windows).
fn main() {
    println!("cargo:rerun-if-changed=app.ico");
    println!("cargo:rerun-if-changed=build.rs");

    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("app.ico");
        res.set("ProductName", "Zapret App");
        res.set("FileDescription", "Zapret App");
        if let Err(e) = res.compile() {
            // Без иконки программа всё равно работает, поэтому сборку не роняем.
            println!("cargo:warning=не удалось вшить иконку: {e}");
        }
    }
}
