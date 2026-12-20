//! Windows 실행 파일에 아이콘과 파일 정보를 넣는다.
fn main() {
    println!("cargo:rerun-if-changed=assets/icon/app.ico");
    #[cfg(windows)]
    {
        let mut res = winresource::WindowsResource::new();
        res.set_icon("assets/icon/app.ico");
        res.set("ProductName", "CLI 번역기");
        res.set("FileDescription", "CLI 번역기");
        if let Err(e) = res.compile() {
            println!("cargo:warning=아이콘을 넣지 못했습니다: {e}");
        }
    }
}
