use verdance::app::Watch;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("capture") => verdance::capture::run(&args[1..]),
        Some("compare") => verdance::capture::compare(&args[1..]),
        Some("planet") => verdance::planet::cache::run(&args[1..]),
        Some("bench") => verdance::bench::run(&args[1..]),
        Some("tour") if args.iter().any(|a| a == "--moon") => verdance::app::run(Some(Watch::Moon)),
        Some("tour") if args.iter().any(|a| a == "--ship") => verdance::app::run(Some(Watch::Ship)),
        Some("tour") => verdance::app::run(Some(Watch::Planet)),
        None => verdance::app::run(None),
        Some(other) => {
            eprintln!("Unknown command `{other}`. Run without arguments to fly, or use `tour`, `tour --moon`, `tour --ship`, `bench`, `planet`, `capture --out DIR` or `compare A B --out DIR`.");
            std::process::exit(2);
        }
    }
}
