// unpack: a safe archive toolkit. Decodes xz, tar, tar.gz and zip with no build scripts and no C, and refuses
// archives that try to write outside the target directory.
mod cli_xz;
mod cli_zstd;
mod inflate;
mod tar;
mod unpack;
mod xz;
mod zip;
mod zstd;

pub const VERSION: &str = "0.2.0";

fn main() {
    let mut args: Vec<String> = std::env::args().collect();
    let prog0 = if args.is_empty() { "unpack".to_string() } else { args.remove(0) };
    let prog = match prog0.rfind('/') { Some(i) => prog0[i + 1..].to_string(), None => prog0 };
    let code = match prog.as_str() {
        "xz" | "unxz" | "xzcat" | "lzcat" | "unlzma" | "lzma" => cli_xz::main_xz(&prog, args),
        "zstd" | "unzstd" | "zstdcat" => cli_zstd::main_zstd(&prog, args),
        _ => {
            if !args.is_empty() && (args[0] == "xz" || args[0] == "unxz" || args[0] == "xzcat") { let p = args.remove(0); cli_xz::main_xz(&p, args) }
            else if !args.is_empty() && (args[0] == "zstd" || args[0] == "unzstd" || args[0] == "zstdcat") { let p = args.remove(0); cli_zstd::main_zstd(&p, args) }
            else { unpack::cli::main_unpack(args) }
        }
    };
    std::process::exit(code);
}
