//! The tokencraft command: the library's commands, with the process as their host.

use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut host = tokencraft::Host::default();
    let mut code = tokencraft::command(&args, &mut host);
    let wrote = std::io::stdout().write_all(&host.out).and_then(|_| std::io::stdout().flush());
    if wrote.and_then(|_| std::io::stderr().write_all(&host.err)).is_err() {
        code = 3;
    }
    std::process::exit(code);
}
