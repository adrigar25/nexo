#[path = "../nexo/build.rs"]
#[allow(dead_code)]
mod icon;

fn main() {
    icon::embed("Nexo", "nexo-agent.exe");
}
