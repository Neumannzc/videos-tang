mod cli;
fn main() {
    if let Err(e) = cli::run() {
        println!("{}", tang_protocol::reply(&serde_json::Value::Null, Err(e)));
        std::process::exit(1)
    }
}
