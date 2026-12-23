// A program without a window that notes when and how it was started, beside itself.
#![windows_subsystem = "windows"]
fn main() {
    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::fs::write(format!("{}.{at}", std::env::current_exe().unwrap().display()), args.join(" ")).unwrap();
}
