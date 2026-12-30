use std::thread;

fn main() {
    println!("start");
    let h = thread::spawn(|| {
        println!("in thread");
        42
    });
    println!("join: {:?}", h.join());
}
