//! Looks for Hue bridges in this network. Asks for nothing else.
fn main() {
    println!("{:?}", vice_lights_engine::win::addresses());
    for b in vice_lights_engine::hue::discover() {
        println!("{} {} {}", b["name"], b["ip"], b["model"]);
    }
}
