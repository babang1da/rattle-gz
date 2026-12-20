// unpack: a safe archive toolkit. Decodes xz, lzma, tar, zip (and gzip through gz) with no build scripts and no C.
mod cli_xz;
mod xz;

pub const VERSION: &str = "0.1.0";

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let prog0 = if args.is_empty() { "unpack".to_string() } else { args.remove(0) };
    let prog = match prog0.rfind('/') { Some(i) => prog0[i + 1..].to_string(), None => prog0 };
    let code = match prog.as_str() {
        "xz" | "unxz" | "xzcat" | "lzcat" | "unlzma" | "lzma" => cli_xz::main_xz(&prog, args),
        _ => {
            if args.is_empty() { eprintln!("usage: unpack xz [OPTION]... [FILE]..."); 2 }
            else if args[0] == "xz" || args[0] == "unxz" || args[0] == "xzcat" { let p = args.remove(0); cli_xz::main_xz(&p, args) }
            else { eprintln!("unpack: unknown command {}", args[0]); 2 }
        }
    };
    std::process::exit(code);
}
