// Вшиваем иконку likdom-hub.ico в .exe (её покажут Проводник, панель задач и заголовок окна).
fn main() {
    println!("cargo:rerun-if-changed=likdom-hub.ico");
    if std::env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("windows") {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("likdom-hub.ico");
        res.set("FileDescription", "Likdom Hub");
        res.set("ProductName", "Likdom Hub");
        res.compile().expect("не удалось вшить иконку");
    }
}
