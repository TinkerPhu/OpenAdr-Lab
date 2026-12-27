//! `pv_model_eval`: the PV hour model over stdin/stdout for the fitter (`lab_forecast::pv_model_eval`).

fn main() {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    if let Err(e) = lab_forecast::pv_model_eval::run(stdin.lock(), stdout.lock()) {
        eprintln!("pv_model_eval: {e}");
        std::process::exit(1);
    }
}
