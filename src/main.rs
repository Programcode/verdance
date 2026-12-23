fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("capture") => verdance::capture::run(&args[1..]),
        Some("compare") => verdance::capture::compare(&args[1..]),
        Some("bench") => verdance::bench::run(&args[1..]),
        Some("tour") => verdance::app::run(true),
        None => verdance::app::run(false),
        Some(other) => {
            eprintln!("Unknown command `{other}`. Run without arguments to fly, or use `tour`, `bench`, `capture --out DIR` or `compare A B --out DIR`.");
            std::process::exit(2);
        }
    }
}
