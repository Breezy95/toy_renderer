fn main() -> anyhow::Result<()> {
    #[cfg(not(target_arch = "wasm32"))]
    if std::env::args().any(|argument| argument == "--smoke-test") {
        toy_renderer::run_smoke_test()?;
        return Ok(());
    }
    toy_renderer::run()
}
