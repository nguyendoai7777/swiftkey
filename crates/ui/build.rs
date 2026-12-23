//! Windows: nhúng icon + thông tin phát hành (D-21) vào `swiftkey-ui.exe`. Nền khác không làm gì.

#[path = "../../packaging/windows/resources.rs"]
mod resources;

fn main() {
    resources::embed("swiftkey-ui", "Swiftkey settings");
}
