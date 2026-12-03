fn main() {
    let path = std::env::args().nth(1).expect("path");
    let text = std::fs::read_to_string(&path).expect("read");
    let first = latexpad_core::latex_lint::lint_latex("Warm up.");
    eprintln!("warm-up: {} diags", first.len());

    let t = std::time::Instant::now();
    let diags = latexpad_core::latex_lint::lint_latex(&text);
    eprintln!("{} diagnostics in {:?}", diags.len(), t.elapsed());
    for d in diags {
        let line = text.lines().nth(d.line - 1).unwrap_or("");
        println!("line {:>3}: {}   |   {}", d.line, d.message, line.trim());
    }
}
